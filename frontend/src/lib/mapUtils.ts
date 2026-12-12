import L from 'leaflet';

export interface ParsedCoordPoint {
  lat: number;
  lng: number;
}

export interface HeatSamplePoint {
  lat: number;
  lng: number;
  weight: number;
}

/**
 * Extrae latitud y longitud desde texto plano o enlaces de Google Maps / WhatsApp.
 * Soporta formatos como "15.5049, -87.9721", "15.5049 -87.9721", "@15.5049,-87.9721",
 * "?q=15.5049,-87.9721" y "!3d15.5049!4d-87.9721".
 */
export function parseCoordinateInput(rawInput: string): ParsedCoordPoint | null {
  const text = rawInput.trim();
  if (!text) return null;

  const patterns: RegExp[] = [
    /@(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)/,
    /[?&](?:q|ll|query)=(-?\d+(?:\.\d+)?)\s*[,+\s]\s*(-?\d+(?:\.\d+)?)/i,
    /!3d(-?\d+(?:\.\d+)?)!4d(-?\d+(?:\.\d+)?)/,
    /(-?\d{1,2}\.\d+)\s*[,;\s/|]+\s*(-?\d{1,3}\.\d+)/,
  ];

  for (const rx of patterns) {
    const m = text.match(rx);
    if (!m) continue;
    const lat = Number(m[1]);
    const lng = Number(m[2]);
    if (
      Number.isFinite(lat) &&
      Number.isFinite(lng) &&
      lat >= -90 &&
      lat <= 90 &&
      lng >= -180 &&
      lng <= 180
    ) {
      return { lat, lng };
    }
  }
  return null;
}

/**
 * Capa térmica radial en Canvas para Leaflet sin dependencias externas.
 * Pondera la densidad real de órdenes sobre pines de colonias geolocalizadas.
 */
export class LeafletHeatCanvasLayer extends L.Layer {
  private mapRef: L.Map | null = null;
  private canvas: HTMLCanvasElement | null = null;
  private circleStamp: HTMLCanvasElement | null = null;
  private lastStampRadius = 0;
  private points: HeatSamplePoint[] = [];
  private gradientLut: Uint8ClampedArray;

  constructor(points: HeatSamplePoint[] = []) {
    super();
    this.points = points;
    this.gradientLut = LeafletHeatCanvasLayer.buildGradientLut();
  }

  private static buildGradientLut(): Uint8ClampedArray {
    const gradCanvas = document.createElement('canvas');
    gradCanvas.width = 256;
    gradCanvas.height = 1;
    const ctx = gradCanvas.getContext('2d');
    if (!ctx) return new Uint8ClampedArray(256 * 4);
    const grad = ctx.createLinearGradient(0, 0, 256, 0);
    grad.addColorStop(0.0, 'rgba(14, 165, 233, 0.0)');
    grad.addColorStop(0.22, 'rgba(14, 165, 233, 0.55)');
    grad.addColorStop(0.48, 'rgba(16, 185, 129, 0.72)');
    grad.addColorStop(0.72, 'rgba(245, 158, 11, 0.85)');
    grad.addColorStop(0.92, 'rgba(239, 68, 68, 0.94)');
    grad.addColorStop(1.0, 'rgba(220, 38, 38, 0.98)');
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, 256, 1);
    return ctx.getImageData(0, 0, 256, 1).data;
  }

  private getCircleStamp(totalRadius: number): HTMLCanvasElement {
    if (this.circleStamp && this.lastStampRadius === totalRadius) {
      return this.circleStamp;
    }
    const c = document.createElement('canvas');
    const size = totalRadius * 2;
    c.width = size;
    c.height = size;
    const ctx = c.getContext('2d');
    if (ctx) {
      const grad = ctx.createRadialGradient(
        totalRadius,
        totalRadius,
        totalRadius * 0.15,
        totalRadius,
        totalRadius,
        totalRadius
      );
      grad.addColorStop(0, 'rgba(0, 0, 0, 1)');
      grad.addColorStop(0.55, 'rgba(0, 0, 0, 0.45)');
      grad.addColorStop(1, 'rgba(0, 0, 0, 0)');
      ctx.fillStyle = grad;
      ctx.fillRect(0, 0, size, size);
    }
    this.circleStamp = c;
    this.lastStampRadius = totalRadius;
    return c;
  }

  public setPoints(points: HeatSamplePoint[]): void {
    this.points = points;
    this.redraw();
  }

  override onAdd(map: L.Map): this {
    this.mapRef = map;
    if (!this.canvas) {
      const canvas = L.DomUtil.create('canvas', 'leaflet-heatmap-layer leaflet-zoom-hide') as HTMLCanvasElement;
      canvas.style.position = 'absolute';
      canvas.style.pointerEvents = 'none';
      canvas.style.zIndex = '350';
      this.canvas = canvas;
    }
    const pane = map.getPanes().overlayPane;
    pane.appendChild(this.canvas);
    map.on('moveend zoomend resize', this.handleViewChange, this);
    this.redraw();
    return this;
  }

  override onRemove(map: L.Map): this {
    map.off('moveend zoomend resize', this.handleViewChange, this);
    if (this.canvas && this.canvas.parentNode) {
      this.canvas.parentNode.removeChild(this.canvas);
    }
    this.mapRef = null;
    return this;
  }

  private handleViewChange = (): void => {
    this.redraw();
  };

  public redraw(): void {
    const map = this.mapRef;
    const canvas = this.canvas;
    if (!map || !canvas) return;

    const size = map.getSize();
    if (size.x <= 0 || size.y <= 0) return;

    const topLeft = map.containerPointToLayerPoint([0, 0]);
    L.DomUtil.setPosition(canvas, topLeft);
    if (canvas.width !== size.x || canvas.height !== size.y) {
      canvas.width = size.x;
      canvas.height = size.y;
    }

    const ctx = canvas.getContext('2d', { willReadFrequently: true });
    if (!ctx) return;
    ctx.clearRect(0, 0, size.x, size.y);

    if (this.points.length === 0) return;

    let maxWeight = 1;
    for (const pt of this.points) {
      if (pt.weight > maxWeight) maxWeight = pt.weight;
    }

    const zoom = map.getZoom();
    const radius = Math.round(Math.max(24, Math.min(58, 22 + (zoom - 11) * 5)));
    const stamp = this.getCircleStamp(radius);
    const pad = radius;

    for (const pt of this.points) {
      if (pt.weight <= 0) continue;
      const px = map.latLngToContainerPoint([pt.lat, pt.lng]);
      if (px.x < -pad || px.y < -pad || px.x > size.x + pad || px.y > size.y + pad) {
        continue;
      }
      // Escala raíz cuadrada para que focos medianos sigan siendo visibles junto al pico máximo
      const norm = Math.sqrt(pt.weight / maxWeight);
      ctx.globalAlpha = Math.max(0.16, Math.min(0.95, 0.14 + norm * 0.81));
      ctx.drawImage(stamp, px.x - radius, px.y - radius);
    }

    ctx.globalAlpha = 1;
    const img = ctx.getImageData(0, 0, size.x, size.y);
    const data = img.data;
    const lut = this.gradientLut;

    for (let i = 0; i < data.length; i += 4) {
      const alpha = data[i + 3];
      if (alpha === 0) continue;
      const offset = alpha * 4;
      data[i] = lut[offset];
      data[i + 1] = lut[offset + 1];
      data[i + 2] = lut[offset + 2];
      data[i + 3] = Math.min(220, Math.round(lut[offset + 3] * 0.92));
    }
    ctx.putImageData(img, 0, 0);
  }
}
