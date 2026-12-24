<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import ModalShell from './components/ModalShell.svelte';
  import OrdexaSelect from './components/OrdexaSelect.svelte';
  import L from 'leaflet';
  import 'leaflet/dist/leaflet.css';
  import '@geoman-io/leaflet-geoman-free';
  import '@geoman-io/leaflet-geoman-free/dist/leaflet-geoman.css';

  import {
    createSector,
    deleteColoniaPin,
    deleteSector,
    fetchDocsKmlFiles,
    fetchMapOverview,
    fetchOrderTypes,
    fetchSubcategories,
    geocodeColonia,
    importDocsKml,
    importKmlSectors,
    locateMapPoint,
    recalculateMapSectors,
    saveColoniaPin,
    updateSector,
    updateSectorGeometry,
  } from './api';
  import type {
    Base,
    DocsKmlFileInfo,
    LocateMapPointResponse,
    MapColoniaPinView,
    MapOverviewResponse,
    MapSectorView,
    OperationSubcategory,
    OrderTypeConfig,
    UnlocatedColoniaItem,
  } from './types';
  import { sanitizeHexColor } from './filterUtils';
  import { LeafletHeatCanvasLayer, parseCoordinateInput } from './mapUtils';
  import { onDomainEvent } from './state/domainEvents';

  interface Props {
    isDarkMode?: boolean;
    canEditMap?: boolean;
    bases?: Base[];
    selectedBases?: Set<string>;
    baseFilterMode?: 'include' | 'exclude';
    orderTypes?: OrderTypeConfig[];
    subcategories?: OperationSubcategory[];
    onOpenSectorDrilldown?: (
      sectorName: string,
      baseName?: string,
      category?: string,
      statusScope?: 'ALL' | 'OPEN' | 'EXECUTED'
    ) => void;
    onOpenColoniaDrilldown?: (
      coloniaName: string,
      baseName?: string,
      category?: string,
      statusScope?: 'ALL' | 'OPEN' | 'EXECUTED'
    ) => void;
    onOpenOrder?: (orderId: string, customerCode: string, sequential?: string | null) => void;
    onSectorsChanged?: () => void;
    onNotify?: (msg: string, type?: 'success' | 'error' | 'info' | 'warning', title?: string) => void;
  }

  let {
    isDarkMode = true,
    canEditMap = true,
    bases = [],
    selectedBases = new Set<string>(),
    baseFilterMode = 'include',
    orderTypes = [],
    subcategories = [],
    onOpenSectorDrilldown,
    onOpenColoniaDrilldown,
    onOpenOrder,
    onSectorsChanged,
    onNotify,
  }: Props = $props();

  const COLOR_SWATCHES = [
    '#0080FF',
    '#AAFFFF',
    '#FF557F',
    '#FFFF00',
    '#10B981',
    '#F59E0B',
    '#8B5CF6',
    '#FF5500',
    '#00557F',
    '#00FF00',
    '#AAAAFF',
    '#EC4899',
  ];

  const PIN_AUTO_DETAIL_ZOOM = 14;
  const PIN_AUTO_NAME_ZOOM = 15;

  function createPlainTextTooltipNode(text: string): HTMLElement {
    const span = document.createElement('span');
    span.textContent = text;
    return span;
  }

  function createPinChipElement(pin: MapColoniaPinView, showColoniaName: boolean, pinColor: string): HTMLElement {
    const el = document.createElement('div');
    el.className = 'jantrar-pin-chip';
    el.style.borderColor = pinColor;

    const dot = document.createElement('span');
    dot.className = 'jantrar-pin-chip-dot';
    dot.style.backgroundColor = pinColor;
    el.appendChild(dot);

    const text = document.createElement('span');
    text.className = 'jantrar-pin-chip-text';
    text.textContent = showColoniaName
      ? `${pin.colonia_name} · ${pin.total_orders}`
      : `${pin.total_orders} OT`;
    el.appendChild(text);
    return el;
  }

  function createTechCoordElement(): HTMLElement {
    const wrap = document.createElement('div');
    wrap.className = 'jantrar-coord-pin';
    const core = document.createElement('span');
    core.className = 'jantrar-coord-pin-core';
    core.textContent = 'TEC';
    wrap.appendChild(core);
    return wrap;
  }

  function formatDistanceLabel(km?: number | null): string {
    if (km == null || !Number.isFinite(km)) return '—';
    if (km < 1) return `${Math.round(km * 1000)} m`;
    return `${km.toFixed(1)} km`;
  }

  // Estado UI reactivo (Svelte 5)
  let overview = $state<MapOverviewResponse | null>(null);
  let loading = $state<boolean>(false);
  let statusScope = $state<'ALL' | 'OPEN' | 'EXECUTED'>('ALL');
  let colorMode = $state<'sector' | 'heatmap_sectors' | 'heatmap_density'>('sector');
  let baseLayerStyle = $state<'osm' | 'esri_streets' | 'satellite' | 'dark'>('osm');
  let showLabels = $state<boolean>(true);
  let pinDisplayMode = $state<'auto' | 'always' | 'hidden'>('auto');
  let currentZoom = $state<number>(12);
  let isLeftPanelOpen = $state<boolean>(typeof window !== 'undefined' ? window.innerWidth >= 1024 : true);
  let showMobileVisualControls = $state<boolean>(false);
  let leftPanelTab = $state<'sectors' | 'colonias'>('sectors');

  function closeLeftPanelOnMobile() {
    if (typeof window !== 'undefined' && window.innerWidth < 1024) {
      isLeftPanelOpen = false;
    }
  }
  let searchQuery = $state<string>('');
  let hiddenSectorIds = $state<Set<string>>(new Set());
  let selectedSectorId = $state<string | null>(null);
  let unsubOrdersReload: (() => void) | null = null;

  // Filtro por Tipos de OT y Subcategorías JANTRAR
  let localOrderTypes = $state<OrderTypeConfig[]>([]);
  let localSubcategories = $state<OperationSubcategory[]>([]);
  let selectedCategories = $state<Set<string>>(new Set());
  let selectedOrderTypes = $state<Set<string>>(new Set());
  let isOrderTypePanelOpen = $state<boolean>(false);
  let orderTypeSearch = $state<string>('');

  // Buscador y despacho por coordenadas de técnico (Lat, Lng / Google Maps)
  let coordInput = $state<string>('');
  let locatingCoord = $state<boolean>(false);
  let coordStatusScope = $state<'OPEN' | 'ALL'>('OPEN');
  let locateResult = $state<LocateMapPointResponse | null>(null);

  // Modo edición / dibujo en mapa
  let isDrawingNew = $state<boolean>(false);
  let editingSectorId = $state<string | null>(null);
  let autoAssignOnGeometrySave = $state<boolean>(true);
  let savingGeometry = $state<boolean>(false);

  // Modal nuevo sector dibujado
  let pendingNewGeoJson = $state<any | null>(null);
  let isNewSectorModalOpen = $state<boolean>(false);
  let newSectorName = $state<string>('');
  let newSectorCode = $state<string>('');
  let newSectorBaseId = $state<string>('');
  let newSectorColor = $state<string>('#0080FF');
  let newSectorOpacity = $state<number>(0.35);
  let newSectorDescription = $state<string>('');
  let newSectorAutoAssign = $state<boolean>(true);
  let creatingSector = $state<boolean>(false);

  // Edición de metadatos / estilo del sector seleccionado
  let editName = $state<string>('');
  let editCode = $state<string>('');
  let editBaseId = $state<string>('');
  let editColor = $state<string>('#0080FF');
  let editOpacity = $state<number>(0.35);
  let editDescription = $state<string>('');
  let savingSectorMeta = $state<boolean>(false);
  let confirmDeleteId = $state<string | null>(null);

  // Importación KML / KMZ
  let isImportModalOpen = $state<boolean>(false);
  let docsKmlFiles = $state<DocsKmlFileInfo[]>([]);
  let importBaseId = $state<string>('');
  let importOverwrite = $state<boolean>(true);
  let importAutoMatchPrefix = $state<boolean>(true);
  let importAutoAssignPins = $state<boolean>(true);
  let importingKml = $state<boolean>(false);
  let selectedKmlFile = $state<File | null>(null);

  // Ubicación de colonias sobre mapa + Nominatim
  let placingColoniaName = $state<string | null>(null);
  let placingColoniaBaseName = $state<string | null>(null);
  let geocodingColonia = $state<string | null>(null);
  let recalculating = $state<boolean>(false);

  // Referencias Leaflet no reactivas (para no envolver instancias Leaflet en Proxy Svelte)
  let mapContainerEl: HTMLDivElement | null = null;
  let map: L.Map | null = null;
  let tileLayer: L.TileLayer | null = null;
  let tileOverlayLayer: L.TileLayer | null = null;
  let polygonsGroup: L.LayerGroup | null = null;
  let pinsGroup: L.LayerGroup | null = null;
  let coordMarkerGroup: L.LayerGroup | null = null;
  let heatCanvasLayer: LeafletHeatCanvasLayer | null = null;
  let sectorLayerMap = new Map<string, L.Polygon>();
  let activeEditLayer: L.Polygon | null = null;
  let resizeObserver: ResizeObserver | null = null;
  let hasInitialFittedBounds = false;
  let invalidateTimer: number | null = null;
  let isDestroyed = false;
  let mapLoadAbortController: AbortController | null = null;
  let locateAbortController: AbortController | null = null;

  function notify(msg: string, type: 'success' | 'error' | 'info' | 'warning' = 'info', title?: string) {
    if (onNotify) {
      onNotify(msg, type, title);
    }
  }

  let selectedSector = $derived.by(() => {
    if (!overview || !selectedSectorId) return null;
    return overview.sectors.find(s => s.id === selectedSectorId) ?? null;
  });

  let filteredSectors = $derived.by(() => {
    if (!overview) return [] as MapSectorView[];
    const q = searchQuery.trim().toLowerCase();
    return overview.sectors.filter(s => {
      if (!q) return true;
      return (
        s.name.toLowerCase().includes(q) ||
        (s.code && s.code.toLowerCase().includes(q)) ||
        s.base_name.toLowerCase().includes(q) ||
        s.linked_colonias.some(c => c.toLowerCase().includes(q))
      );
    });
  });

  let filteredPins = $derived.by(() => {
    if (!overview) return [] as MapColoniaPinView[];
    const q = searchQuery.trim().toLowerCase();
    return overview.colonia_pins.filter(p => {
      if (!q) return true;
      return (
        p.colonia_name.toLowerCase().includes(q) ||
        (p.sector_name && p.sector_name.toLowerCase().includes(q))
      );
    });
  });

  let filteredUnlocated = $derived.by(() => {
    if (!overview) return [] as UnlocatedColoniaItem[];
    const q = searchQuery.trim().toLowerCase();
    return overview.unlocated_colonias.filter(c => {
      if (!q) return true;
      return (
        c.colonia_name.toLowerCase().includes(q) ||
        (c.sector_name && c.sector_name.toLowerCase().includes(q))
      );
    });
  });

  let effectiveOrderTypes = $derived(orderTypes.length > 0 ? orderTypes : localOrderTypes);
  let effectiveSubcategories = $derived(subcategories.length > 0 ? subcategories : localSubcategories);

  let filteredOrderTypesCatalog = $derived.by(() => {
    const q = orderTypeSearch.trim().toLowerCase();
    return effectiveOrderTypes.filter(ot => {
      if (selectedCategories.size > 0) {
        const cat = (ot.operation_category || '').trim().toUpperCase();
        if (!selectedCategories.has(cat)) return false;
      }
      if (!q) return true;
      return ot.name.toLowerCase().includes(q);
    });
  });

  let activeTypeFilterCount = $derived(selectedCategories.size + selectedOrderTypes.size);

  let maxSectorOrders = $derived.by(() => {
    if (!overview || overview.sectors.length === 0) return 1;
    let m = 1;
    for (const s of overview.sectors) {
      if (s.total_orders > m) m = s.total_orders;
    }
    return m;
  });

  $effect(() => {
    if (bases.length > 0 && !newSectorBaseId) {
      newSectorBaseId = bases[0].id;
    }
    if (bases.length > 0 && !importBaseId) {
      importBaseId = bases[0].id;
    }
  });

  $effect(() => {
    if (selectedSector) {
      editName = selectedSector.name;
      editCode = selectedSector.code || '';
      editBaseId = selectedSector.base_id;
      editColor = selectedSector.color_hex || '#0080FF';
      editOpacity = selectedSector.fill_opacity ?? 0.35;
      editDescription = selectedSector.description || '';
    }
  });

  // Recargar si cambian las bases globales del sidebar
  let lastBasesSignature = '';
  $effect(() => {
    const sig = `${baseFilterMode}:${Array.from(selectedBases).sort().join(',')}`;
    if (sig !== lastBasesSignature) {
      lastBasesSignature = sig;
      if (map) {
        loadMapData(false);
      }
    }
  });

  function getHeatmapColor(ordersCount: number, maxOrders: number): string {
    if (ordersCount <= 0) return '#64748B';
    const ratio = ordersCount / Math.max(1, maxOrders);
    if (ratio >= 0.7) return '#EF4444';
    if (ratio >= 0.4) return '#F59E0B';
    if (ratio >= 0.15) return '#0EA5E9';
    return '#10B981';
  }

  function geoJsonToLatLngs(geom: any): any {
    if (!geom || !geom.type || !Array.isArray(geom.coordinates)) return null;
    if (geom.type === 'Polygon') {
      return geom.coordinates.map((ring: number[][]) =>
        ring.map(pt => [pt[1], pt[0]] as [number, number])
      );
    }
    if (geom.type === 'MultiPolygon') {
      return geom.coordinates.map((poly: number[][][]) =>
        poly.map(ring => ring.map(pt => [pt[1], pt[0]] as [number, number]))
      );
    }
    return null;
  }

  function applyBaseTileLayer(style: 'osm' | 'esri_streets' | 'satellite' | 'dark') {
    if (!map) return;
    if (tileLayer) {
      map.removeLayer(tileLayer);
      tileLayer = null;
    }
    if (tileOverlayLayer) {
      map.removeLayer(tileOverlayLayer);
      tileOverlayLayer = null;
    }

    if (style === 'satellite') {
      tileLayer = L.tileLayer(
        'https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}',
        {
          attribution: '&copy; Esri World Imagery',
          maxZoom: 19,
        }
      );
      tileLayer.addTo(map);
      tileOverlayLayer = L.tileLayer(
        'https://server.arcgisonline.com/ArcGIS/rest/services/Reference/World_Boundaries_and_Places/MapServer/tile/{z}/{y}/{x}',
        {
          maxZoom: 19,
        }
      );
      tileOverlayLayer.addTo(map);
    } else if (style === 'esri_streets') {
      tileLayer = L.tileLayer(
        'https://server.arcgisonline.com/ArcGIS/rest/services/World_Street_Map/MapServer/tile/{z}/{y}/{x}',
        {
          attribution: '&copy; Esri World Street Map',
          maxZoom: 19,
        }
      );
      tileLayer.addTo(map);
    } else if (style === 'dark') {
      tileLayer = L.tileLayer(
        'https://server.arcgisonline.com/ArcGIS/rest/services/Canvas/World_Dark_Gray_Base/MapServer/tile/{z}/{y}/{x}',
        {
          attribution: '&copy; Esri Dark Gray Canvas',
          maxZoom: 16,
        }
      );
      tileLayer.addTo(map);
      tileOverlayLayer = L.tileLayer(
        'https://server.arcgisonline.com/ArcGIS/rest/services/Canvas/World_Dark_Gray_Reference/MapServer/tile/{z}/{y}/{x}',
        {
          maxZoom: 16,
        }
      );
      tileOverlayLayer.addTo(map);
    } else {
      tileLayer = L.tileLayer(
        'https://tile.openstreetmap.org/{z}/{x}/{y}.png',
        {
          attribution: '&copy; OpenStreetMap contributors',
          maxZoom: 19,
        }
      );
      tileLayer.addTo(map);
    }
  }

  function renderCoordOverlay() {
    if (!map || !coordMarkerGroup) return;
    coordMarkerGroup.clearLayers();
    if (!locateResult) return;

    const { latitude, longitude, matched_sector } = locateResult;
    const circle = L.circle([latitude, longitude], {
      radius: 900,
      color: '#F59E0B',
      weight: 1.5,
      dashArray: '5, 5',
      fillColor: '#F59E0B',
      fillOpacity: 0.08,
      interactive: false,
    });
    circle.addTo(coordMarkerGroup);

    const icon = L.divIcon({
      className: 'jantrar-coord-icon-wrap',
      html: createTechCoordElement(),
      iconSize: [34, 34],
      iconAnchor: [17, 17],
    });
    const marker = L.marker([latitude, longitude], { icon, zIndexOffset: 900 });
    marker.bindTooltip(
      createPlainTextTooltipNode(
        `Punto Técnico (${latitude.toFixed(5)}, ${longitude.toFixed(5)})${
          matched_sector ? ` · Sector ${matched_sector.name}` : ' · Fuera de polígono'
        }`
      ),
      { direction: 'top', offset: [0, -14] }
    );
    marker.addTo(coordMarkerGroup);
  }

  function renderMapLayers(fitToAll = false) {
    if (!map || !polygonsGroup || !pinsGroup || !overview) return;

    // Cancelar edición activa antes de reconstruir capas si no coincide
    if (activeEditLayer && !editingSectorId) {
      try {
        (activeEditLayer as any).pm?.disable();
      } catch (err) {
        console.debug('Geoman disable fallback:', err);
      }
      activeEditLayer = null;
    }

    polygonsGroup.clearLayers();
    pinsGroup.clearLayers();
    sectorLayerMap.clear();

    const zoom = map.getZoom();
    currentZoom = zoom;
    const isDensityHeat = colorMode === 'heatmap_density';
    const isSectorChoropleth = colorMode === 'heatmap_sectors';

    const bounds = L.latLngBounds([]);

    for (const sec of overview.sectors) {
      if (hiddenSectorIds.has(sec.id)) continue;
      const latlngs = geoJsonToLatLngs(sec.polygon_geojson);
      if (!latlngs) continue;

      const isSelected = selectedSectorId === sec.id;
      const isCoordMatched = locateResult?.matched_sector?.id === sec.id;
      const isEditingThis = editingSectorId === sec.id;

      const sectorHex = sanitizeHexColor(sec.color_hex, '#0080FF');
      const fillColor = isSectorChoropleth
        ? getHeatmapColor(sec.total_orders, maxSectorOrders)
        : sectorHex;

      const poly = L.polygon(latlngs, {
        color: isSelected ? '#FFFFFF' : isCoordMatched ? '#FBBF24' : fillColor,
        weight: isSelected || isCoordMatched ? 3 : isDensityHeat ? 1.5 : 2,
        opacity: isDensityHeat ? 0.65 : 0.95,
        dashArray: isDensityHeat && !isSelected && !isCoordMatched ? '4, 4' : undefined,
        fillColor,
        fillOpacity: isDensityHeat
          ? isSelected || isCoordMatched ? 0.14 : 0.04
          : isSelected || isCoordMatched
            ? Math.min(0.65, (sec.fill_opacity ?? 0.35) + 0.15)
            : (sec.fill_opacity ?? 0.35),
      });

      if (showLabels) {
        const badgeText =
          sec.total_orders > 0
            ? `${sec.name}: ${sec.total_orders} OT`
            : sec.name;
        poly.bindTooltip(createPlainTextTooltipNode(badgeText), {
          permanent: true,
          direction: 'center',
          className: 'jantrar-sector-label',
        });
      }

      poly.on('click', (ev) => {
        if (placingColoniaName) {
          handleMapLocationPicked(ev.latlng.lat, ev.latlng.lng);
          L.DomEvent.stopPropagation(ev);
          return;
        }
        if (editingSectorId && editingSectorId !== sec.id) {
          return;
        }
        selectedSectorId = sec.id;
        confirmDeleteId = null;
        renderMapLayers(false);
      });

      poly.addTo(polygonsGroup);
      sectorLayerMap.set(sec.id, poly);
      bounds.extend(poly.getBounds());

      if (isEditingThis) {
        activeEditLayer = poly;
        (poly as any).pm?.enable({
          allowSelfIntersection: false,
          snappable: true,
          snapDistance: 15,
        });
      }
    }

    // Capa térmica KDE real por densidad geográfica de OTs en colonias
    if (isDensityHeat) {
      const heatPts = overview.colonia_pins
        .filter(pin => pin.total_orders > 0 && (!pin.sector_id || !hiddenSectorIds.has(pin.sector_id)))
        .map(pin => ({
          lat: pin.latitude,
          lng: pin.longitude,
          weight: pin.total_orders,
        }));
      if (!heatCanvasLayer) {
        heatCanvasLayer = new LeafletHeatCanvasLayer(heatPts);
      } else {
        heatCanvasLayer.setPoints(heatPts);
      }
      if (!map.hasLayer(heatCanvasLayer)) {
        heatCanvasLayer.addTo(map);
      }
    } else if (heatCanvasLayer && map.hasLayer(heatCanvasLayer)) {
      map.removeLayer(heatCanvasLayer);
    }

    // Zoom semántico para evitar saturación visual: vista general muestra solo totales de sector,
    // al hacer zoom (14+) o enfocar un sector se despliegan chips con el número de OTs por colonia.
    const focusOnlySelectedSector =
      pinDisplayMode === 'auto' && zoom < PIN_AUTO_DETAIL_ZOOM && zoom >= 13 && selectedSectorId !== null;
    const shouldShowPins =
      pinDisplayMode === 'always' ||
      (pinDisplayMode === 'auto' && (zoom >= PIN_AUTO_DETAIL_ZOOM || focusOnlySelectedSector));

    if (shouldShowPins) {
      const showColoniaName = zoom >= PIN_AUTO_NAME_ZOOM || focusOnlySelectedSector;
      for (const pin of overview.colonia_pins) {
        if (pin.sector_id && hiddenSectorIds.has(pin.sector_id)) continue;
        if (focusOnlySelectedSector && pin.sector_id !== selectedSectorId) continue;

        const pinColor = sanitizeHexColor(pin.sector_color, '#38BDF8');
        const icon = L.divIcon({
          className: 'jantrar-pin-icon-wrap',
          html: createPinChipElement(pin, showColoniaName, pinColor),
          iconSize: [0, 0],
          iconAnchor: [0, 0],
        });
        const marker = L.marker([pin.latitude, pin.longitude], { icon });

        marker.bindTooltip(
          createPlainTextTooltipNode(
            `${pin.colonia_name} • ${pin.total_orders} OTs (${pin.open_orders} ab.) · Inst ${pin.installations_count} / Rep ${pin.repairs_count}${
              pin.sector_name ? ` · ${pin.sector_name}` : ' · Sin sector'
            }`
          ),
          { direction: 'top', offset: [0, -10] }
        );

        marker.on('click', () => {
          if (placingColoniaName) return;
          if (selectedSectorId) {
            closeSectorInspector();
          }
          if (onOpenColoniaDrilldown) {
            onOpenColoniaDrilldown(
              pin.colonia_name,
              pin.base_name || undefined,
              undefined,
              statusScope
            );
          }
        });

        marker.addTo(pinsGroup);
        bounds.extend([pin.latitude, pin.longitude]);
      }
    }

    renderCoordOverlay();

    if (fitToAll && bounds.isValid()) {
      map.invalidateSize({ animate: false });
      map.fitBounds(bounds.pad(0.06), { maxZoom: 15, animate: false });
      hasInitialFittedBounds = true;
    }
  }

  async function loadMapData(fitToBounds = false) {
    if (isDestroyed) return;
    mapLoadAbortController?.abort();
    const controller = new AbortController();
    mapLoadAbortController = controller;
    loading = true;
    try {
      const basesParam = selectedBases.size > 0 ? Array.from(selectedBases) : undefined;
      const catsParam = selectedCategories.size > 0 ? Array.from(selectedCategories) : undefined;
      const otsParam = selectedOrderTypes.size > 0 ? Array.from(selectedOrderTypes) : undefined;
      const nextOverview = await fetchMapOverview(
        {
          bases: basesParam,
          baseMode: basesParam ? baseFilterMode : undefined,
          status_scope: statusScope,
          order_types: otsParam,
          operation_categories: catsParam,
        },
        { signal: controller.signal }
      );
      if (isDestroyed || mapLoadAbortController !== controller) return;
      overview = nextOverview;
      renderMapLayers(fitToBounds || !hasInitialFittedBounds);
    } catch (e: any) {
      if (e?.isAborted || isDestroyed || mapLoadAbortController !== controller) return;
      notify(e.message || 'No se pudo cargar el mapa de sectores.', 'error', 'Error en Mapa');
    } finally {
      if (mapLoadAbortController === controller) {
        mapLoadAbortController = null;
        if (!isDestroyed) loading = false;
      }
    }
  }

  async function loadCatalogFilters() {
    try {
      const [ots, subs] = await Promise.all([
        orderTypes.length === 0 ? fetchOrderTypes() : Promise.resolve(orderTypes),
        subcategories.length === 0 ? fetchSubcategories() : Promise.resolve(subcategories),
      ]);
      if (isDestroyed) return;
      if (orderTypes.length === 0) localOrderTypes = ots;
      if (subcategories.length === 0) localSubcategories = subs;
    } catch (err: any) {
      if (!err?.isAborted) {
        console.debug('Fallback order types/subcategories map filter load error:', err);
      }
    }
  }

  async function refreshActiveCoordinateQuery() {
    if (!locateResult || isDestroyed) return;
    await runLocatePoint(locateResult.latitude, locateResult.longitude, false);
  }

  async function runLocatePoint(lat: number, lng: number, focusView = true) {
    if (isDestroyed) return;
    locateAbortController?.abort();
    const controller = new AbortController();
    locateAbortController = controller;
    locatingCoord = true;
    try {
      const basesParam = selectedBases.size > 0 ? Array.from(selectedBases) : undefined;
      const catsParam = selectedCategories.size > 0 ? Array.from(selectedCategories) : undefined;
      const otsParam = selectedOrderTypes.size > 0 ? Array.from(selectedOrderTypes) : undefined;
      const res = await locateMapPoint(
        {
          lat,
          lng,
          status_scope: coordStatusScope,
          order_types: otsParam,
          operation_categories: catsParam,
          bases: basesParam,
          baseMode: basesParam ? baseFilterMode : undefined,
          limit: 40,
        },
        { signal: controller.signal }
      );
      if (isDestroyed || locateAbortController !== controller) return;
      locateResult = res;
      if (focusView) {
        selectedSectorId = null;
        if (map) {
          map.setView([lat, lng], Math.max(map.getZoom(), 15));
        }
      }
      renderMapLayers(false);
    } catch (err: any) {
      if (err?.isAborted || isDestroyed || locateAbortController !== controller) return;
      notify(err?.message || 'No se pudo consultar la coordenada en el mapa.', 'error', 'Error');
    } finally {
      if (locateAbortController === controller) {
        locateAbortController = null;
        if (!isDestroyed) locatingCoord = false;
      }
    }
  }

  async function handleLocateCoordinates(e?: Event) {
    e?.preventDefault();
    const parsed = parseCoordinateInput(coordInput);
    if (!parsed) {
      notify(
        'Formato no reconocido. Pega coordenadas como "15.5049, -87.9721" o un enlace de Google Maps que incluya "@lat,lng".',
        'warning',
        'Coordenadas inválidas'
      );
      return;
    }
    await runLocatePoint(parsed.lat, parsed.lng, true);
  }

  function clearLocatedCoordinate() {
    locateResult = null;
    coordInput = '';
    renderMapLayers(false);
  }

  function toggleCategoryFilter(code: string) {
    const upper = code.trim().toUpperCase();
    const next = new Set(selectedCategories);
    if (next.has(upper)) next.delete(upper);
    else next.add(upper);
    selectedCategories = next;
    void loadMapData(false);
    void refreshActiveCoordinateQuery();
  }

  function toggleOrderTypeFilter(name: string) {
    const upper = name.trim().toUpperCase();
    const next = new Set(selectedOrderTypes);
    if (next.has(upper)) next.delete(upper);
    else next.add(upper);
    selectedOrderTypes = next;
    void loadMapData(false);
    void refreshActiveCoordinateQuery();
  }

  function clearTypeFilters() {
    selectedCategories = new Set();
    selectedOrderTypes = new Set();
    orderTypeSearch = '';
    void loadMapData(false);
    void refreshActiveCoordinateQuery();
  }

  function cyclePinDisplayMode() {
    if (pinDisplayMode === 'auto') pinDisplayMode = 'always';
    else if (pinDisplayMode === 'always') pinDisplayMode = 'hidden';
    else pinDisplayMode = 'auto';
    renderMapLayers(false);
  }

  function closeSectorInspector() {
    selectedSectorId = null;
    confirmDeleteId = null;
    renderMapLayers(false);
  }

  function openSectorDrilldownFromCard(category?: string) {
    const sector = selectedSector;
    if (!sector) return;
    closeSectorInspector();
    onOpenSectorDrilldown?.(sector.name, sector.base_name, category, statusScope);
  }

  function openColoniaDrilldownFromCard(colName: string) {
    const sector = selectedSector;
    if (!sector) return;
    closeSectorInspector();
    onOpenColoniaDrilldown?.(colName, sector.base_name, undefined, statusScope);
  }

  async function loadDocsKmlCatalog() {
    try {
      docsKmlFiles = await fetchDocsKmlFiles();
    } catch {
      docsKmlFiles = [];
    }
  }

  onMount(() => {
    if (!mapContainerEl) return;

    map = L.map(mapContainerEl, {
      center: [15.5049, -87.9721], // San Pedro Sula
      zoom: 12,
      zoomControl: false,
    });

    L.control.zoom({ position: 'bottomright' }).addTo(map);
    applyBaseTileLayer(baseLayerStyle);

    polygonsGroup = L.layerGroup().addTo(map);
    pinsGroup = L.layerGroup().addTo(map);
    coordMarkerGroup = L.layerGroup().addTo(map);

    map.on('zoomend', () => {
      if (!map) return;
      currentZoom = map.getZoom();
      renderMapLayers(false);
    });

    map.pm.setLang('es');
    map.on('pm:create', (e: any) => {
      if (!canEditMap) {
        if (e.layer) map?.removeLayer(e.layer);
        return;
      }
      const createdLayer = e.layer;
      if (createdLayer && typeof createdLayer.toGeoJSON === 'function') {
        const gj = createdLayer.toGeoJSON();
        pendingNewGeoJson = gj.geometry;
        map?.removeLayer(createdLayer);
        isDrawingNew = false;
        newSectorName = '';
        newSectorCode = '';
        newSectorDescription = '';
        newSectorColor = COLOR_SWATCHES[(overview?.sectors.length ?? 0) % COLOR_SWATCHES.length];
        newSectorOpacity = 0.35;
        if (bases.length > 0 && !newSectorBaseId) {
          newSectorBaseId = bases[0].id;
        }
        isNewSectorModalOpen = true;
      }
    });

    map.on('click', (ev: L.LeafletMouseEvent) => {
      if (!canEditMap) return;
      if (placingColoniaName) {
        handleMapLocationPicked(ev.latlng.lat, ev.latlng.lng);
      }
    });

    loadMapData(true);
    loadCatalogFilters();
    if (canEditMap) {
      loadDocsKmlCatalog();
    }
    unsubOrdersReload = onDomainEvent('dashboard:techProdReload', () => {
      if (!isDestroyed) void loadMapData(false);
    });

    if (typeof ResizeObserver !== 'undefined') {
      resizeObserver = new ResizeObserver(() => {
        if (!isDestroyed) map?.invalidateSize({ animate: false });
      });
      resizeObserver.observe(mapContainerEl);
    }
    invalidateTimer = window.setTimeout(() => {
      invalidateTimer = null;
      if (!isDestroyed) {
        map?.invalidateSize({ animate: false });
      }
    }, 120);
  });

  onDestroy(() => {
    isDestroyed = true;
    unsubOrdersReload?.();
    unsubOrdersReload = null;
    mapLoadAbortController?.abort();
    mapLoadAbortController = null;
    locateAbortController?.abort();
    locateAbortController = null;

    if (invalidateTimer !== null) {
      window.clearTimeout(invalidateTimer);
      invalidateTimer = null;
    }
    if (resizeObserver) {
      resizeObserver.disconnect();
      resizeObserver = null;
    }

    if (activeEditLayer) {
      try {
        (activeEditLayer as any).pm?.disable?.();
      } catch {
        // ignore Geoman disable errors during teardown
      }
      activeEditLayer = null;
    }

    if (map) {
      try {
        (map as any).pm?.disableDraw?.();
        (map as any).pm?.disableGlobalEditMode?.();
        (map as any).pm?.disableGlobalDragMode?.();
        (map as any).pm?.disableGlobalRemovalMode?.();
      } catch {
        // ignore Geoman cleanup errors during teardown
      }

      if (heatCanvasLayer && map.hasLayer(heatCanvasLayer)) {
        map.removeLayer(heatCanvasLayer);
      }
      heatCanvasLayer = null;

      if (polygonsGroup) {
        polygonsGroup.clearLayers();
        polygonsGroup.remove();
        polygonsGroup = null;
      }
      if (pinsGroup) {
        pinsGroup.clearLayers();
        pinsGroup.remove();
        pinsGroup = null;
      }
      if (coordMarkerGroup) {
        coordMarkerGroup.clearLayers();
        coordMarkerGroup.remove();
        coordMarkerGroup = null;
      }
      if (tileLayer) {
        tileLayer.remove();
        tileLayer = null;
      }
      if (tileOverlayLayer) {
        tileOverlayLayer.remove();
        tileOverlayLayer = null;
      }

      sectorLayerMap.clear();
      // Execute map.remove() BEFORE detaching events so Leaflet/Geoman 'unload' listeners run and unbind global handlers.
      map.remove();
      map = null;
    }

    overview = null;
    locateResult = null;
    loading = false;
    locatingCoord = false;
  });

  function handleChangeBaseLayer(style: 'osm' | 'esri_streets' | 'satellite' | 'dark') {
    baseLayerStyle = style;
    applyBaseTileLayer(style);
  }

  function handleZoomToAll() {
    if (!map || !overview) return;
    map.invalidateSize({ animate: false });
    const bounds = L.latLngBounds([]);
    for (const poly of sectorLayerMap.values()) {
      bounds.extend(poly.getBounds());
    }
    for (const pin of overview.colonia_pins) {
      bounds.extend([pin.latitude, pin.longitude]);
    }
    if (bounds.isValid()) {
      map.fitBounds(bounds.pad(0.06), { maxZoom: 15, animate: false });
    } else {
      map.setView([15.5049, -87.9721], 12);
    }
  }

  function focusSector(sec: MapSectorView) {
    selectedSectorId = sec.id;
    confirmDeleteId = null;
    if (hiddenSectorIds.has(sec.id)) {
      const next = new Set(hiddenSectorIds);
      next.delete(sec.id);
      hiddenSectorIds = next;
    }
    renderMapLayers(false);
    const layer = sectorLayerMap.get(sec.id);
    if (layer && map) {
      const b = layer.getBounds();
      if (b.isValid()) {
        map.fitBounds(b.pad(0.18), { maxZoom: 16 });
      }
    }
    closeLeftPanelOnMobile();
  }

  function toggleSectorVisibility(id: string) {
    const next = new Set(hiddenSectorIds);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    hiddenSectorIds = next;
    renderMapLayers(false);
  }

  function startDrawingPolygon() {
    if (!canEditMap || !map) return;
    placingColoniaName = null;
    if (editingSectorId) cancelEditGeometry();
    if (isDrawingNew) {
      map.pm.disableDraw();
      isDrawingNew = false;
      return;
    }
    isDrawingNew = true;
    map.pm.enableDraw('Polygon', {
      snappable: true,
      snapDistance: 15,
      templineStyle: { color: '#0080FF', weight: 2 },
      hintlineStyle: { color: '#38BDF8', dashArray: [5, 5] },
      pathOptions: { color: '#0080FF', fillColor: '#0080FF', fillOpacity: 0.35 },
    });
    notify(
      'Haz clic en el mapa para trazar los vértices del nuevo sector y cierra el polígono haciendo clic en el primer punto.',
      'info',
      'Modo Dibujo Activo'
    );
  }

  async function handleSaveNewSector(e: Event) {
    e.preventDefault();
    if (!newSectorName.trim() || !newSectorBaseId) {
      notify('Debes indicar el nombre del sector y la base operativa.', 'warning', 'Datos incompletos');
      return;
    }
    creatingSector = true;
    try {
      const created = await createSector({
        name: newSectorName.trim(),
        code: newSectorCode.trim() || newSectorName.trim(),
        base_id: newSectorBaseId,
        description: newSectorDescription.trim() || undefined,
        color_hex: newSectorColor,
        fill_opacity: newSectorOpacity,
        polygon_geojson: pendingNewGeoJson,
        auto_assign_pins: newSectorAutoAssign,
      });
      isNewSectorModalOpen = false;
      pendingNewGeoJson = null;
      selectedSectorId = created.id;
      notify(`Sector "${created.name}" creado y guardado en el mapa.`, 'success', 'Sector Creado');
      await loadMapData(false);
      onSectorsChanged?.();
    } catch (err: any) {
      notify(err.message || 'No se pudo guardar el sector.', 'error', 'Error');
    } finally {
      creatingSector = false;
    }
  }

  function startEditGeometry(sec: MapSectorView) {
    if (!canEditMap) return;
    if (!sec.polygon_geojson) {
      // Si el sector existía solo en catálogo sin polígono aún, dibujarlo ahora
      if (!map) return;
      selectedSectorId = sec.id;
      isDrawingNew = false;
      notify(
        `Traza el polígono para "${sec.name}" directamente en el mapa.`,
        'info',
        'Definir Polígono del Sector'
      );
      const safeSectorHex = sanitizeHexColor(sec.color_hex, '#0080FF');
      map.pm.enableDraw('Polygon', {
        snappable: true,
        snapDistance: 15,
        pathOptions: { color: safeSectorHex, fillColor: safeSectorHex, fillOpacity: 0.35 },
      });
      // Hook temporal de un solo uso para asociar a este sector
      map.once('pm:create', async (ev: any) => {
        try {
          const gj = ev.layer?.toGeoJSON?.();
          if (ev.layer) map?.removeLayer(ev.layer);
          if (gj?.geometry) {
            await updateSectorGeometry(sec.id, {
              polygon_geojson: gj.geometry,
              auto_assign_pins: autoAssignOnGeometrySave,
            });
            notify(`Polígono asignado a "${sec.name}".`, 'success', 'Polígono Guardado');
            await loadMapData(false);
            onSectorsChanged?.();
          }
        } catch (err: any) {
          notify(
            err?.message || `No se pudo guardar el polígono para "${sec.name}".`,
            'error',
            'Error al Guardar Polígono'
          );
        }
      });
      return;
    }

    editingSectorId = sec.id;
    renderMapLayers(false);
    const layer = sectorLayerMap.get(sec.id);
    if (layer && map) {
      const b = layer.getBounds();
      if (b.isValid()) map.fitBounds(b.pad(0.18), { maxZoom: 16 });
    }
    notify(
      `Arrastra los nodos blancos para ajustar la forma de "${sec.name}" y presiona "Guardar Polígono".`,
      'info',
      'Edición de Polígono'
    );
  }

  function cancelEditGeometry() {
    if (activeEditLayer) {
      try {
        (activeEditLayer as any).pm?.disable();
      } catch (err) {
        console.debug('Geoman disable fallback:', err);
      }
      activeEditLayer = null;
    }
    editingSectorId = null;
    renderMapLayers(false);
  }

  async function saveEditedGeometry() {
    if (!editingSectorId || !activeEditLayer) return;
    savingGeometry = true;
    try {
      const gj = (activeEditLayer as any).toGeoJSON();
      await updateSectorGeometry(editingSectorId, {
        polygon_geojson: gj.geometry,
        color_hex: editColor,
        fill_opacity: editOpacity,
        auto_assign_pins: autoAssignOnGeometrySave,
      });
      if (activeEditLayer) {
        try {
          (activeEditLayer as any).pm?.disable();
        } catch (err) {
          console.debug('Geoman disable fallback:', err);
        }
        activeEditLayer = null;
      }
      editingSectorId = null;
      notify('Geometría del sector actualizada correctamente.', 'success', 'Polígono Actualizado');
      await loadMapData(false);
      onSectorsChanged?.();
    } catch (err: any) {
      notify(err.message || 'No se pudo actualizar la geometría.', 'error', 'Error');
    } finally {
      savingGeometry = false;
    }
  }

  async function handleSaveSectorMeta(e: Event) {
    e.preventDefault();
    if (!selectedSector) return;
    if (!editName.trim() || !editBaseId) {
      notify('Nombre y Base son obligatorios.', 'warning', 'Validación');
      return;
    }
    savingSectorMeta = true;
    try {
      await updateSector(selectedSector.id, {
        name: editName.trim(),
        code: editCode.trim() || undefined,
        base_id: editBaseId,
        description: editDescription.trim() || undefined,
        is_active: selectedSector.is_active,
        color_hex: editColor,
        fill_opacity: editOpacity,
      });
      notify(`Sector "${editName.trim()}" actualizado.`, 'success', 'Cambios Guardados');
      await loadMapData(false);
      onSectorsChanged?.();
    } catch (err: any) {
      notify(err.message || 'Error al actualizar el sector.', 'error', 'Error');
    } finally {
      savingSectorMeta = false;
    }
  }

  async function handleDeleteSector(sec: MapSectorView) {
    try {
      await deleteSector(sec.id);
      if (selectedSectorId === sec.id) selectedSectorId = null;
      if (editingSectorId === sec.id) editingSectorId = null;
      confirmDeleteId = null;
      notify(`Sector "${sec.name}" eliminado del mapa y catálogo.`, 'info', 'Sector Eliminado');
      await loadMapData(false);
      onSectorsChanged?.();
    } catch (err: any) {
      notify(err.message || 'No se pudo eliminar el sector.', 'error', 'Error');
    }
  }

  async function handleImportDocsKmlFile(filename: string) {
    importingKml = true;
    try {
      const res = await importDocsKml({
        filename,
        default_base_id: importBaseId || undefined,
        overwrite_existing: importOverwrite,
        auto_match_base_prefix: importAutoMatchPrefix,
        auto_assign_pins: importAutoAssignPins,
      });
      isImportModalOpen = false;
      hasInitialFittedBounds = false;
      const autoPinTxt =
        res.auto_assigned_pins_count && res.auto_assigned_pins_count > 0
          ? ` · ${res.auto_assigned_pins_count} pines auto-sectorizados`
          : '';
      notify(
        `Importados: ${res.created_count} nuevos, ${res.updated_count} actualizados (${res.warnings.length} avisos)${autoPinTxt}.`,
        'success',
        'KML / KMZ Importado'
      );
      await loadMapData(true);
      onSectorsChanged?.();
    } catch (err: any) {
      notify(err.message || 'Error importando archivo KML de docs/.', 'error', 'Error de Importación');
    } finally {
      importingKml = false;
    }
  }

  async function handleUploadKmlFile(e: Event) {
    e.preventDefault();
    if (!selectedKmlFile) {
      notify('Selecciona un archivo .kml o .kmz primero.', 'warning', 'Archivo requerido');
      return;
    }
    importingKml = true;
    try {
      const res = await importKmlSectors(selectedKmlFile, {
        default_base_id: importBaseId || undefined,
        overwrite_existing: importOverwrite,
        auto_match_base_prefix: importAutoMatchPrefix,
        auto_assign_pins: importAutoAssignPins,
      });
      isImportModalOpen = false;
      selectedKmlFile = null;
      hasInitialFittedBounds = false;
      const autoPinTxt =
        res.auto_assigned_pins_count && res.auto_assigned_pins_count > 0
          ? ` · ${res.auto_assigned_pins_count} pines auto-sectorizados`
          : '';
      notify(
        `Importados: ${res.created_count} nuevos, ${res.updated_count} actualizados, ${res.skipped_count} omitidos${autoPinTxt}.`,
        'success',
        'Mapa KML / KMZ Cargado'
      );
      await loadMapData(true);
      onSectorsChanged?.();
    } catch (err: any) {
      notify(err.message || 'No se pudo procesar el KML/KMZ.', 'error', 'Error de Importación');
    } finally {
      importingKml = false;
    }
  }

  function startPlacingColonia(coloniaName: string, baseName?: string | null) {
    if (isDrawingNew && map) {
      map.pm.disableDraw();
      isDrawingNew = false;
    }
    if (editingSectorId) cancelEditGeometry();
    placingColoniaName = coloniaName;
    placingColoniaBaseName = baseName || null;
    closeLeftPanelOnMobile();
    notify(
      `Haz clic en el punto del mapa correspondiente a "${coloniaName}". Si cae dentro de un polígono, se sectorizará automáticamente.`,
      'info',
      'Ubicar Colonia en Mapa'
    );
  }

  async function handleMapLocationPicked(lat: number, lng: number) {
    if (!placingColoniaName) return;
    const colName = placingColoniaName;
    const baseName = placingColoniaBaseName;
    const matchedBase = bases.find(b => b.name.toUpperCase() === (baseName || '').toUpperCase());
    placingColoniaName = null;
    placingColoniaBaseName = null;

    try {
      const res = await saveColoniaPin({
        colonia_name: colName,
        latitude: lat,
        longitude: lng,
        base_id: matchedBase?.id,
        source: 'MANUAL',
        auto_assign_sector: true,
      });
      if (res.auto_matched_sector_name) {
        notify(
          `"${colName}" ubicada y auto-vinculada al sector ${res.auto_matched_sector_name}.`,
          'success',
          'Auto-sectorización Exitosa'
        );
      } else {
        notify(
          `"${colName}" ubicada en el mapa (fuera de los polígonos actuales).`,
          'info',
          'Pin Guardado'
        );
      }
      await loadMapData(false);
      onSectorsChanged?.();
    } catch (err: any) {
      notify(err.message || 'No se pudo guardar el pin.', 'error', 'Error');
    }
  }

  async function handleGeocodeColonia(col: UnlocatedColoniaItem) {
    if (geocodingColonia) return;
    geocodingColonia = col.colonia_name;
    try {
      const matchedBase = bases.find(b => b.name.toUpperCase() === (col.base_name || '').toUpperCase());
      const geoRes = await geocodeColonia({
        colonia_name: col.colonia_name,
        base_name: col.base_name || undefined,
        base_id: matchedBase?.id ?? null,
      });
      if (!geoRes.found || geoRes.latitude == null || geoRes.longitude == null) {
        notify(
          `OSM no encontró coordenadas exactas para "${col.colonia_name}". Usa "Ubicar" y haz clic manual en el mapa.`,
          'warning',
          'No encontrada en OSM'
        );
        return;
      }
      const lat = Number(geoRes.latitude);
      const lng = Number(geoRes.longitude);
      if (!Number.isFinite(lat) || !Number.isFinite(lng)) return;

      const res = await saveColoniaPin({
        colonia_name: col.colonia_name,
        latitude: lat,
        longitude: lng,
        base_id: matchedBase?.id,
        source: geoRes.source || 'NOMINATIM',
        auto_assign_sector: true,
      });

      if (map) map.setView([lat, lng], 15);
      if (res.auto_matched_sector_name) {
        notify(
          `"${col.colonia_name}" ubicada automáticamente en sector ${res.auto_matched_sector_name}.`,
          'success',
          'Geocodificación Exitosa'
        );
      } else {
        notify(
          `Coordenadas guardadas para "${col.colonia_name}" (ajusta el polígono o muévela manualmente si cayó fuera).`,
          'info',
          'Ubicación Guardada'
        );
      }
      await loadMapData(false);
      onSectorsChanged?.();
    } catch (err: any) {
      const msg =
        err?.status === 408
          ? 'Tiempo de espera agotado al consultar el servicio de geocodificación.'
          : err?.message || 'Error al buscar colonia en OpenStreetMap.';
      notify(msg, 'error', 'Error');
    } finally {
      geocodingColonia = null;
    }
  }

  async function handleRemoveColoniaPin(coloniaName: string) {
    try {
      await deleteColoniaPin(coloniaName);
      notify(`Pin de "${coloniaName}" eliminado del mapa.`, 'info', 'Pin Eliminado');
      await loadMapData(false);
    } catch (err: any) {
      notify(err.message || 'No se pudo quitar el pin.', 'error', 'Error');
    }
  }

  async function handleRecalculateAllPins() {
    recalculating = true;
    try {
      const res = await recalculateMapSectors();
      notify(
        `Se evaluaron ${res.pins_checked} pines: ${res.matched_count} vinculados automáticamente a su sector poligonal (${res.unmatched_count} fuera de cobertura).`,
        'success',
        'Auto-sectorización Completa'
      );
      await loadMapData(false);
      onSectorsChanged?.();
    } catch (err: any) {
      notify(err.message || 'Error al recalcular sectores.', 'error', 'Error');
    } finally {
      recalculating = false;
    }
  }

  function handleExportGeoJson() {
    if (!overview) return;
    const features = overview.sectors
      .filter(s => !!s.polygon_geojson)
      .map(s => ({
        type: 'Feature',
        properties: {
          id: s.id,
          name: s.name,
          code: s.code,
          base: s.base_name,
          color_hex: s.color_hex,
          fill_opacity: s.fill_opacity,
          total_orders: s.total_orders,
          open_orders: s.open_orders,
        },
        geometry: s.polygon_geojson,
      }));
    const blob = new Blob(
      [JSON.stringify({ type: 'FeatureCollection', features }, null, 2)],
      { type: 'application/geo+json' }
    );
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = 'cobertura_sectores_ordexa.geojson';
    a.click();
    URL.revokeObjectURL(url);
  }
</script>

<div class={`flex-1 h-full flex flex-col min-h-0 rounded-2xl border overflow-hidden shadow-lg ${
  isDarkMode ? 'bg-[#0b1120] border-slate-800' : 'bg-white border-slate-200'
}`}>
  <!-- BARRA SUPERIOR DE HERRAMIENTAS DEL MAPA -->
  <div class={`px-2.5 lg:px-4 py-2 lg:py-2.5 border-b flex flex-wrap items-center justify-between gap-2 flex-shrink-0 ${
    isDarkMode ? 'bg-[#060a14] border-slate-800/80' : 'bg-slate-50 border-slate-200'
  }`}>
    <div class="flex flex-wrap items-center gap-2">
      <button
        type="button"
        onclick={() => isLeftPanelOpen = !isLeftPanelOpen}
        class={`px-2.5 py-1.5 rounded-lg text-xs font-bold border flex items-center gap-1.5 transition cursor-pointer ${
          isDarkMode
            ? 'bg-slate-900 border-slate-700 text-slate-200 hover:border-slate-500'
            : 'bg-white border-slate-300 text-slate-700 hover:bg-slate-100'
        }`}
        title={isLeftPanelOpen ? 'Ocultar panel de capas' : 'Mostrar panel de capas'}
      >
        <svg class="w-4 h-4 text-[#0080FF]" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 6h16M4 12h10M4 18h16"/></svg>
        <span>{isLeftPanelOpen ? 'Ocultar Capas' : 'Capas'}</span>
      </button>

      <button
        type="button"
        onclick={() => (showMobileVisualControls = !showMobileVisualControls)}
        class={`sm:hidden px-2.5 py-1.5 rounded-lg text-xs font-bold border flex items-center gap-1.5 transition cursor-pointer ${
          showMobileVisualControls
            ? 'bg-[#0080FF] border-[#0080FF] text-white'
            : isDarkMode
              ? 'bg-slate-900 border-slate-700 text-slate-200'
              : 'bg-white border-slate-300 text-slate-700'
        }`}
        title="Mostrar u ocultar controles visuales del mapa"
      >
        <span>{showMobileVisualControls ? 'Ocultar Vista' : 'Vista / Capas'}</span>
      </button>

      {#if canEditMap}
        <button
          type="button"
          onclick={startDrawingPolygon}
          class={`px-3 py-1.5 rounded-lg text-xs font-bold flex items-center gap-1.5 transition cursor-pointer shadow-sm ${
            isDrawingNew
              ? 'bg-amber-600 hover:bg-amber-500 text-white ring-2 ring-amber-400/50'
              : 'bg-[#0080FF] hover:bg-sky-500 text-white'
          }`}
        >
          <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 4v16m8-8H4"/></svg>
          <span>{isDrawingNew ? 'Cancelar Dibujo' : 'Dibujar Sector'}</span>
        </button>

        <button
          type="button"
          onclick={() => { loadDocsKmlCatalog(); isImportModalOpen = true; }}
          class={`px-3 py-1.5 rounded-lg text-xs font-bold border flex items-center gap-1.5 transition cursor-pointer ${
            isDarkMode
              ? 'bg-emerald-500/15 border-emerald-500/40 text-emerald-300 hover:bg-emerald-500/25'
              : 'bg-emerald-50 border-emerald-300 text-emerald-700 hover:bg-emerald-100'
          }`}
        >
          <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 16v1a3 3 0 003 3h10a3 3 0 003-3v-1m-4-8l-4-4m0 0L8 8m4-4v12"/></svg>
          <span>Importar KML / KMZ</span>
        </button>

        {#if (overview?.colonia_pins.length ?? 0) > 0}
          <button
            type="button"
            onclick={handleRecalculateAllPins}
            disabled={recalculating}
            class={`px-2.5 py-1.5 rounded-lg text-xs font-bold border flex items-center gap-1.5 transition cursor-pointer ${
              isDarkMode
                ? 'bg-slate-900 border-slate-700 text-sky-300 hover:border-sky-500/50'
                : 'bg-white border-slate-300 text-sky-700 hover:bg-slate-100'
            }`}
            title="Reevaluar qué colonias ubicadas caen dentro de cada polígono"
          >
            <svg class={`w-3.5 h-3.5 ${recalculating ? 'animate-spin' : ''}`} fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15"/></svg>
            <span>Auto-sectorizar ({overview?.colonia_pins.length})</span>
          </button>
        {/if}
      {:else}
        <span
          class={`px-2.5 py-1 rounded-lg text-[11px] font-semibold border flex items-center gap-1.5 ${
            isDarkMode ? 'bg-slate-900 border-slate-700 text-slate-300' : 'bg-slate-100 border-slate-300 text-slate-700'
          }`}
          title="Tu nivel de acceso solo permite consultar sectores y colonias en modo lectura"
        >
          <span class="w-1.5 h-1.5 rounded-full bg-amber-400"></span>
          <span>Mapa Solo Lectura</span>
        </span>
      {/if}
    </div>

    <!-- Controles visuales derecha -->
    <div class={`${showMobileVisualControls ? 'flex' : 'hidden sm:flex'} flex-wrap items-center gap-2 w-full sm:w-auto`}>
      <!-- Modo visual: Sectores / Carga Zonas / Mapa de Calor KDE -->
      <div class={`inline-flex p-0.5 rounded-lg border ${isDarkMode ? 'bg-[#0b1120] border-slate-800' : 'bg-slate-100 border-slate-300'}`}>
        <button
          type="button"
          onclick={() => { colorMode = 'sector'; renderMapLayers(false); }}
          class={`px-2.5 py-1 rounded text-[11px] font-bold transition cursor-pointer ${
            colorMode === 'sector'
              ? 'bg-[#0080FF] text-white'
              : isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
          }`}
          title="Colores propios de cada sector"
        >
          Sectores
        </button>
        <button
          type="button"
          onclick={() => { colorMode = 'heatmap_sectors'; renderMapLayers(false); }}
          class={`px-2.5 py-1 rounded text-[11px] font-bold transition cursor-pointer ${
            colorMode === 'heatmap_sectors'
              ? 'bg-amber-600 text-white'
              : isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
          }`}
          title="Colorea cada polígono completo según el volumen relativo de OTs"
        >
          Carga Zonas
        </button>
        <button
          type="button"
          onclick={() => { colorMode = 'heatmap_density'; renderMapLayers(false); }}
          class={`px-2.5 py-1 rounded text-[11px] font-bold transition cursor-pointer ${
            colorMode === 'heatmap_density'
              ? 'bg-rose-600 text-white'
              : isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
          }`}
          title="Mapa térmico continuo sobre colonias según tipos de OT y concentración real"
        >
          Mapa Calor
        </button>
      </div>

      <!-- Pines por Zoom: Auto (z14+) / Siempre / Ocultos -->
      <button
        type="button"
        onclick={cyclePinDisplayMode}
        class={`px-2.5 py-1 rounded-lg text-[11px] font-bold border transition cursor-pointer ${
          pinDisplayMode === 'always'
            ? 'bg-emerald-500/15 border-emerald-500/40 text-emerald-400'
            : pinDisplayMode === 'auto'
              ? 'bg-sky-500/15 border-sky-500/40 text-sky-400'
              : isDarkMode ? 'border-slate-700 text-slate-400' : 'border-slate-300 text-slate-600'
        }`}
        title="Alternar visibilidad de chips de colonias: Auto (Zoom 14+), Siempre visibles u Ocultos"
      >
        {pinDisplayMode === 'auto'
          ? `Colonias: Zoom (${Math.round(currentZoom)}/${PIN_AUTO_DETAIL_ZOOM}+)`
          : pinDisplayMode === 'always'
            ? 'Colonias: Siempre'
            : 'Colonias: Ocultas'}
      </button>

      <!-- Mapa Base: OSM / Vial Esri / Satélite / Oscuro -->
      <div class={`inline-flex p-0.5 rounded-lg border ${isDarkMode ? 'bg-[#0b1120] border-slate-800' : 'bg-slate-100 border-slate-300'}`}>
        <button
          type="button"
          onclick={() => handleChangeBaseLayer('osm')}
          class={`px-2 py-1 rounded text-[11px] font-bold transition cursor-pointer ${
            baseLayerStyle === 'osm'
              ? 'bg-slate-700 text-white'
              : isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
          }`}
        >
          Calles
        </button>
        <button
          type="button"
          onclick={() => handleChangeBaseLayer('esri_streets')}
          class={`px-2 py-1 rounded text-[11px] font-bold transition cursor-pointer ${
            baseLayerStyle === 'esri_streets'
              ? 'bg-slate-700 text-white'
              : isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
          }`}
        >
          Vial
        </button>
        <button
          type="button"
          onclick={() => handleChangeBaseLayer('satellite')}
          class={`px-2 py-1 rounded text-[11px] font-bold transition cursor-pointer ${
            baseLayerStyle === 'satellite'
              ? 'bg-slate-700 text-white'
              : isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
          }`}
        >
          Satélite
        </button>
        <button
          type="button"
          onclick={() => handleChangeBaseLayer('dark')}
          class={`px-2 py-1 rounded text-[11px] font-bold transition cursor-pointer ${
            baseLayerStyle === 'dark'
              ? 'bg-slate-700 text-white'
              : isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
          }`}
        >
          Oscuro
        </button>
      </div>

      <button
        type="button"
        onclick={() => { showLabels = !showLabels; renderMapLayers(false); }}
        class={`px-2.5 py-1 rounded-lg text-[11px] font-bold border transition cursor-pointer ${
          showLabels
            ? 'bg-sky-500/15 border-sky-500/40 text-sky-400'
            : isDarkMode ? 'border-slate-700 text-slate-400' : 'border-slate-300 text-slate-600'
        }`}
      >
        Etiquetas
      </button>

      <button
        type="button"
        onclick={handleZoomToAll}
        class={`px-2.5 py-1 rounded-lg text-[11px] font-bold border transition cursor-pointer ${
          isDarkMode ? 'border-slate-700 text-slate-300 hover:text-white' : 'border-slate-300 text-slate-700'
        }`}
        title="Centrar el mapa en todos los sectores"
      >
        Centrar
      </button>

      {#if (overview?.sectors.filter(s => s.polygon_geojson).length ?? 0) > 0}
        <button
          type="button"
          onclick={handleExportGeoJson}
          class={`px-2.5 py-1 rounded-lg text-[11px] font-bold border transition cursor-pointer ${
            isDarkMode ? 'border-slate-700 text-slate-300 hover:text-white' : 'border-slate-300 text-slate-700'
          }`}
          title="Exportar sectores en formato GeoJSON"
        >
          GeoJSON
        </button>
      {/if}
    </div>
  </div>

  <!-- BARRA RÁPIDA: LOCALIZADOR DE COORDENADAS DEL TÉCNICO + RESUMEN FILTRO TIPOS -->
  <div class={`px-2.5 lg:px-4 py-1.5 border-b flex flex-wrap items-center justify-between gap-2 flex-shrink-0 ${
    isDarkMode ? 'bg-[#080d1a] border-slate-800/80' : 'bg-white border-slate-200'
  }`}>
    <form onsubmit={handleLocateCoordinates} class="flex flex-wrap items-center gap-1.5 w-full lg:w-auto lg:flex-1 min-w-0">
      <div class="relative flex-1 min-w-[180px] sm:min-w-[210px] max-w-md">
        <input
          type="text"
          bind:value={coordInput}
          placeholder="Pegar Lat, Lng del técnico o link Google Maps (ej. 15.5049, -87.9721)..."
          class={`w-full pl-8 pr-3 py-1 text-xs rounded-lg border font-mono ${
            isDarkMode
              ? 'bg-[#060a14] border-slate-700 text-white placeholder-slate-500 focus:border-[#0080FF]'
              : 'bg-slate-50 border-slate-300 text-slate-900 focus:border-[#0080FF]'
          } outline-none`}
        />
        <svg class="w-3.5 h-3.5 text-amber-400 absolute left-2.5 top-1.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M17.657 16.657L13.414 20.9a1.998 1.998 0 01-2.827 0l-4.244-4.243a8 8 0 1111.314 0z"/><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15 11a3 3 0 11-6 0 3 3 0 016 0z"/></svg>
      </div>
      <div class="w-[126px] shrink-0">
        <OrdexaSelect
          ariaLabel="Estado de OTs cercanas a consultar"
          options={[
            { value: 'OPEN', label: 'OTs Abiertas' },
            { value: 'ALL', label: 'Todas las OTs' },
          ]}
          bind:value={coordStatusScope}
          size="xs"
          searchable={false}
          minMenuWidth={140}
          {isDarkMode}
          triggerClass="min-h-[30px] sm:min-h-[26px] px-2 text-[11px] font-bold"
          onchange={() => { void refreshActiveCoordinateQuery(); }}
        />
      </div>
      <button
        type="submit"
        disabled={locatingCoord}
        class="px-3 py-1.5 sm:py-1 rounded-lg bg-amber-600 hover:bg-amber-500 disabled:opacity-60 text-white text-[11px] font-bold transition cursor-pointer"
      >
        {locatingCoord ? 'Buscando...' : 'Ubicar Técnico'}
      </button>
      {#if locateResult}
        <button
          type="button"
          onclick={clearLocatedCoordinate}
          class={`px-2 py-1 rounded-lg border text-[11px] font-bold transition cursor-pointer ${
            isDarkMode ? 'border-slate-700 text-slate-300 hover:text-white' : 'border-slate-300 text-slate-700 hover:bg-slate-100'
          }`}
        >
          Limpiar Pin
        </button>
      {/if}
    </form>

    {#if activeTypeFilterCount > 0}
      <div class="flex items-center gap-1.5 text-[11px]">
        <span class="px-2 py-0.5 rounded-full bg-rose-500/15 border border-rose-500/35 text-rose-300 font-bold">
          Filtro Tipos ORDEXA: {activeTypeFilterCount} activo(s)
        </span>
        <button
          type="button"
          onclick={clearTypeFilters}
          class="text-slate-400 hover:text-white underline cursor-pointer"
        >
          Restablecer
        </button>
      </div>
    {/if}
  </div>

  <!-- CUERPO PRINCIPAL: PANEL LEYENDA MY MAPS + LIENZO DE MAPA -->
  <div class="flex-1 flex min-h-0 relative">
    <!-- PANEL IZQUIERDO ESTILO LEYENDA GOOGLE MY MAPS (OVERLAY DRAWER EN < 1024px) -->
    {#if isLeftPanelOpen}
      <button
        type="button"
        aria-label="Cerrar panel de capas"
        onclick={() => isLeftPanelOpen = false}
        class="lg:hidden fixed inset-0 z-[955] bg-black/50 backdrop-blur-xs cursor-pointer"
      ></button>
      <div class={`w-80 max-w-[86vw] lg:max-w-none flex-shrink-0 border-r flex flex-col min-h-0 absolute inset-y-0 left-0 z-[960] shadow-2xl lg:static lg:z-auto lg:shadow-none ${
        isDarkMode ? 'bg-[#080d1a] border-slate-800/80' : 'bg-slate-50/95 lg:bg-slate-50/90 border-slate-200'
      }`}>
        <div class={`lg:hidden px-3 py-2 border-b flex items-center justify-between text-xs font-bold ${
          isDarkMode ? 'border-slate-800 text-white' : 'border-slate-200 text-slate-900'
        }`}>
          <span>Capas y Sectores</span>
          <button
            type="button"
            onclick={() => isLeftPanelOpen = false}
            aria-label="Cerrar panel"
            class="p-1 rounded-lg text-slate-400 hover:text-white cursor-pointer"
          >
            ✕
          </button>
        </div>
        <!-- Filtro Universo de OTs + Buscador -->
        <div class={`p-3 border-b space-y-2.5 ${isDarkMode ? 'border-slate-800/80' : 'border-slate-200'}`}>
          <div class={`grid grid-cols-3 p-0.5 rounded-lg border ${isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-white border-slate-300'}`}>
            <button
              type="button"
              onclick={() => { statusScope = 'ALL'; loadMapData(false); }}
              class={`py-1 rounded text-[11px] font-bold transition cursor-pointer ${
                statusScope === 'ALL' ? 'bg-slate-700 text-white' : 'text-slate-400 hover:text-white'
              }`}
            >
              Todas
            </button>
            <button
              type="button"
              onclick={() => { statusScope = 'OPEN'; loadMapData(false); }}
              class={`py-1 rounded text-[11px] font-bold transition cursor-pointer ${
                statusScope === 'OPEN' ? 'bg-amber-600 text-white' : 'text-slate-400 hover:text-white'
              }`}
            >
              Abiertas
            </button>
            <button
              type="button"
              onclick={() => { statusScope = 'EXECUTED'; loadMapData(false); }}
              class={`py-1 rounded text-[11px] font-bold transition cursor-pointer ${
                statusScope === 'EXECUTED' ? 'bg-emerald-600 text-white' : 'text-slate-400 hover:text-white'
              }`}
            >
              Ejecutadas
            </button>
          </div>

          <div class="relative">
            <input
              type="text"
              bind:value={searchQuery}
              placeholder="Buscar sector o colonia..."
              class={`w-full pl-8 pr-7 py-1.5 text-xs rounded-lg border ${
                isDarkMode
                  ? 'bg-[#060a14] border-slate-700 text-white placeholder-slate-500'
                  : 'bg-white border-slate-300 text-slate-900'
              }`}
            />
            <svg class="w-3.5 h-3.5 text-slate-400 absolute left-2.5 top-2" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"/></svg>
            {#if searchQuery}
              <button
                type="button"
                onclick={() => searchQuery = ''}
                class="absolute right-2 top-2 text-slate-400 hover:text-white cursor-pointer"
                title="Limpiar"
              >
                <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"/></svg>
              </button>
            {/if}
          </div>

          <!-- Filtro por Tipos de OT y Categorías JANTRAR -->
          <div>
            <button
              type="button"
              onclick={() => isOrderTypePanelOpen = !isOrderTypePanelOpen}
              class={`w-full px-2.5 py-1.5 rounded-lg border flex items-center justify-between text-[11px] font-bold transition cursor-pointer ${
                activeTypeFilterCount > 0
                  ? 'bg-rose-500/15 border-rose-500/40 text-rose-300'
                  : isDarkMode ? 'bg-[#060a14] border-slate-700 text-slate-300 hover:border-slate-500' : 'bg-white border-slate-300 text-slate-700'
              }`}
            >
              <span>
                Tipos de OT ORDEXA {activeTypeFilterCount > 0 ? `(${activeTypeFilterCount})` : '(Todos)'}
              </span>
              <span class="text-[10px] opacity-75">{isOrderTypePanelOpen ? '▲' : '▼'}</span>
            </button>

            {#if isOrderTypePanelOpen}
              <div class={`mt-1.5 p-2 rounded-xl border space-y-2 ${
                isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-white border-slate-200'
              }`}>
                {#if effectiveSubcategories.length > 0}
                  <div>
                    <div class="flex items-center justify-between mb-1">
                      <span class="text-[10px] font-bold uppercase text-slate-400">Categorías</span>
                      {#if activeTypeFilterCount > 0}
                        <button type="button" onclick={clearTypeFilters} class="text-[10px] text-[#0080FF] hover:underline cursor-pointer">
                          Limpiar todo
                        </button>
                      {/if}
                    </div>
                    <div class="flex flex-wrap gap-1">
                      {#each effectiveSubcategories as sub (sub.id)}
                        {@const upperCode = sub.code.trim().toUpperCase()}
                        {@const active = selectedCategories.has(upperCode)}
                        <button
                          type="button"
                          onclick={() => toggleCategoryFilter(upperCode)}
                          class={`px-2 py-0.5 rounded-full text-[10px] font-bold border transition cursor-pointer ${
                            active
                              ? 'text-white shadow-sm'
                              : isDarkMode ? 'bg-slate-900/90 border-slate-700 text-slate-300 hover:border-slate-500' : 'bg-slate-50 border-slate-300 text-slate-700'
                          }`}
                          style={active ? `background-color: ${sanitizeHexColor(sub.color, '#0080FF')}; border-color: ${sanitizeHexColor(sub.color, '#0080FF')}` : ''}
                        >
                          {sub.name}
                        </button>
                      {/each}
                    </div>
                  </div>
                {/if}

                {#if effectiveOrderTypes.length > 0}
                  <div>
                    <input
                      type="text"
                      bind:value={orderTypeSearch}
                      placeholder="Buscar tipo específico de OT..."
                      class={`w-full px-2 py-1 mb-1 text-[11px] rounded-md border ${
                        isDarkMode ? 'bg-slate-900 border-slate-700 text-white placeholder-slate-500' : 'bg-slate-50 border-slate-300 text-slate-900'
                      }`}
                    />
                    <div class="max-h-32 overflow-y-auto space-y-0.5 pr-1">
                      {#each filteredOrderTypesCatalog.slice(0, 60) as ot (ot.id)}
                        {@const upperName = ot.name.trim().toUpperCase()}
                        <label class={`flex items-center justify-between gap-1.5 px-1.5 py-0.5 rounded text-[11px] cursor-pointer ${
                          isDarkMode ? 'hover:bg-slate-800/70 text-slate-200' : 'hover:bg-slate-100 text-slate-800'
                        }`}>
                          <span class="flex items-center gap-1.5 min-w-0">
                            <input
                              type="checkbox"
                              checked={selectedOrderTypes.has(upperName)}
                              onchange={() => toggleOrderTypeFilter(upperName)}
                              class="rounded text-[#0080FF]"
                            />
                            <span class="truncate">{ot.name}</span>
                          </span>
                          {#if (ot.orders_count ?? 0) > 0}
                            <span class="text-[10px] font-mono text-slate-400 flex-shrink-0">{ot.orders_count}</span>
                          {/if}
                        </label>
                      {/each}
                    </div>
                  </div>
                {/if}
              </div>
            {/if}
          </div>

          <!-- Pestañas internas del panel izquierdo -->
          <div class="grid grid-cols-2 gap-1.5">
            <button
              type="button"
              onclick={() => leftPanelTab = 'sectors'}
              class={`py-1.5 rounded-lg text-[11px] font-bold border transition cursor-pointer ${
                leftPanelTab === 'sectors'
                  ? 'bg-[#0080FF]/15 border-[#0080FF] text-[#0080FF]'
                  : isDarkMode ? 'border-slate-800 text-slate-400 hover:text-slate-200' : 'border-slate-300 text-slate-600'
              }`}
            >
              Sectores ({filteredSectors.length})
            </button>
            <button
              type="button"
              onclick={() => leftPanelTab = 'colonias'}
              class={`py-1.5 rounded-lg text-[11px] font-bold border transition cursor-pointer ${
                leftPanelTab === 'colonias'
                  ? 'bg-[#0080FF]/15 border-[#0080FF] text-[#0080FF]'
                  : isDarkMode ? 'border-slate-800 text-slate-400 hover:text-slate-200' : 'border-slate-300 text-slate-600'
              }`}
            >
              Colonias ({filteredPins.length}/{filteredUnlocated.length})
            </button>
          </div>
        </div>

        <!-- Contenido scroll del panel izquierdo -->
        <div class="flex-1 overflow-y-auto p-2.5 space-y-2">
          {#if loading && !overview}
            <div class="py-12 text-center text-xs text-slate-400">
              Cargando cobertura y sectores...
            </div>
          {:else if leftPanelTab === 'sectors'}
            {#if filteredSectors.length === 0}
              <div class="p-6 text-center space-y-3">
                <p class="text-xs text-slate-400">
                  No hay sectores poligonales cargados aún.
                </p>
                {#if canEditMap}
                  <button
                    type="button"
                    onclick={() => { loadDocsKmlCatalog(); isImportModalOpen = true; }}
                    class="px-3 py-2 rounded-xl bg-emerald-600 hover:bg-emerald-500 text-white text-xs font-bold transition cursor-pointer"
                  >
                    Importar KML / KMZ ahora
                  </button>
                {/if}
              </div>
            {:else}
              <div class="flex items-center justify-between px-1 pb-1 text-[10px] text-slate-400 uppercase font-bold tracking-wider">
                <span>Capa / Sector</span>
                <button
                  type="button"
                  onclick={() => {
                    if (hiddenSectorIds.size > 0) hiddenSectorIds = new Set();
                    else hiddenSectorIds = new Set(filteredSectors.map(s => s.id));
                    renderMapLayers(false);
                  }}
                  class="text-[#0080FF] hover:underline cursor-pointer"
                >
                  {hiddenSectorIds.size > 0 ? 'Mostrar Todos' : 'Ocultar Todos'}
                </button>
              </div>

              {#each filteredSectors as sec (sec.id)}
                <div class={`p-2.5 rounded-xl border transition-all ${
                  selectedSectorId === sec.id
                    ? 'border-[#0080FF] bg-blue-500/10'
                    : isDarkMode
                      ? 'bg-[#0d1424]/80 border-slate-800 hover:border-slate-600'
                      : 'bg-white border-slate-200 hover:border-slate-400'
                }`}>
                  <div class="flex items-center justify-between gap-2">
                    <div class="flex items-center gap-2 min-w-0 flex-1">
                      <input
                        type="checkbox"
                        checked={!hiddenSectorIds.has(sec.id)}
                        onchange={() => toggleSectorVisibility(sec.id)}
                        class="rounded border-slate-600 text-[#0080FF] cursor-pointer"
                        title="Mostrar u ocultar este sector en el mapa"
                      />
                      <span
                        class="w-3.5 h-3.5 rounded flex-shrink-0 border border-white/30 shadow-sm"
                        style="background-color: {colorMode !== 'sector' ? getHeatmapColor(sec.total_orders, maxSectorOrders) : sanitizeHexColor(sec.color_hex, '#0080FF')}"
                      ></span>
                      <button
                        type="button"
                        onclick={() => focusSector(sec)}
                        class={`text-xs font-black text-left truncate hover:text-[#0080FF] cursor-pointer ${
                          isDarkMode ? 'text-slate-100' : 'text-slate-900'
                        }`}
                      >
                        {sec.name}
                      </button>
                    </div>

                    <button
                      type="button"
                      onclick={() => onOpenSectorDrilldown?.(sec.name, sec.base_name, undefined, statusScope)}
                      class="px-2 py-0.5 rounded-md bg-blue-500/15 text-[#0080FF] hover:bg-[#0080FF] hover:text-white font-mono text-[11px] font-black transition cursor-pointer flex-shrink-0"
                      title="Ver OTs de este sector"
                    >
                      {sec.total_orders} OTs
                    </button>
                  </div>

                  <div class="mt-1.5 flex items-center justify-between text-[10px] text-slate-400 pl-6">
                    <span>{sec.base_code} • {sec.colonias_count} col.</span>
                    <div class="flex items-center gap-1.5 font-mono">
                      {#if !sec.polygon_geojson}
                        <span class="px-1.5 py-0.2 rounded bg-amber-500/15 text-amber-300">Sin polígono</span>
                      {:else}
                        <span class="text-sky-400">{sec.installations_count} in</span>
                        <span class="text-amber-400">{sec.repairs_count} rp</span>
                      {/if}
                    </div>
                  </div>
                </div>
              {/each}
            {/if}
          {:else}
            <!-- PESTAÑA DE COLONIAS (PINES EN MAPA + SIN UBICAR) -->
            {#if filteredPins.length > 0}
              <div class="px-1 pt-1 text-[10px] font-bold uppercase tracking-wider text-emerald-400">
                Pines Ubicados en Mapa ({filteredPins.length})
              </div>
              {#each filteredPins as pin (pin.id)}
                <div class={`p-2 rounded-xl border text-xs ${
                  isDarkMode ? 'bg-[#0d1424]/80 border-slate-800' : 'bg-white border-slate-200'
                }`}>
                  <div class="flex items-center justify-between gap-2">
                    <button
                      type="button"
                      onclick={() => {
                        if (map) map.setView([pin.latitude, pin.longitude], 15);
                        closeLeftPanelOnMobile();
                      }}
                      class={`font-bold text-left truncate hover:text-[#0080FF] cursor-pointer ${
                        isDarkMode ? 'text-slate-100' : 'text-slate-900'
                      }`}
                    >
                      {pin.colonia_name}
                    </button>
                    <button
                      type="button"
                      onclick={() => onOpenColoniaDrilldown?.(pin.colonia_name, pin.base_name || undefined, undefined, statusScope)}
                      class="px-1.5 py-0.5 rounded bg-blue-500/15 text-[#0080FF] font-mono text-[10px] font-bold cursor-pointer"
                    >
                      {pin.total_orders}
                    </button>
                  </div>
                  <div class="mt-1 flex items-center justify-between text-[10px] text-slate-400">
                    <span class="truncate">
                      Sector: <strong class={pin.sector_name ? 'text-emerald-400' : 'text-amber-400'}>
                        {pin.sector_name || 'Fuera de polígono'}
                      </strong>
                    </span>
                    {#if canEditMap}
                      <button
                        type="button"
                        onclick={() => handleRemoveColoniaPin(pin.colonia_name)}
                        class="text-rose-400 hover:underline cursor-pointer"
                      >
                        Quitar pin
                      </button>
                    {/if}
                  </div>
                </div>
              {/each}
            {/if}

            <div class="px-1 pt-2 text-[10px] font-bold uppercase tracking-wider text-amber-400">
              Colonias sin Pin en Mapa ({filteredUnlocated.length})
            </div>
            {#each filteredUnlocated.slice(0, 80) as col (col.colonia_name)}
              <div class={`p-2 rounded-xl border text-xs space-y-1.5 ${
                placingColoniaName === col.colonia_name
                  ? 'border-[#0080FF] bg-blue-500/10'
                  : isDarkMode ? 'bg-[#0d1424]/60 border-slate-800' : 'bg-white border-slate-200'
              }`}>
                <div class="flex items-center justify-between gap-2">
                  <span class={`font-bold truncate ${isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>
                    {col.colonia_name}
                  </span>
                  <span class="px-1.5 py-0.5 rounded bg-slate-800 text-slate-300 font-mono text-[10px] flex-shrink-0">
                    {col.total_orders} OTs
                  </span>
                </div>
                <div class="flex items-center justify-between gap-1.5">
                  <span class="text-[10px] text-slate-400 truncate">
                    {col.sector_name ? `Sector: ${col.sector_name}` : 'Sin sector aún'}
                  </span>
                  {#if canEditMap}
                    <div class="flex items-center gap-1 flex-shrink-0">
                      <button
                        type="button"
                        onclick={() => startPlacingColonia(col.colonia_name, col.base_name)}
                        class="px-2 py-0.5 rounded bg-[#0080FF]/20 hover:bg-[#0080FF] text-[#0080FF] hover:text-white text-[10px] font-bold transition cursor-pointer"
                        title="Haz clic aquí y luego toca la ubicación exacta en el mapa"
                      >
                        Ubicar
                      </button>
                      <button
                        type="button"
                        onclick={() => handleGeocodeColonia(col)}
                        disabled={geocodingColonia === col.colonia_name}
                        class="px-2 py-0.5 rounded bg-emerald-500/15 hover:bg-emerald-600 text-emerald-400 hover:text-white text-[10px] font-bold transition cursor-pointer"
                        title="Intentar localizar automáticamente con OpenStreetMap"
                      >
                        {geocodingColonia === col.colonia_name ? '...' : 'Auto'}
                      </button>
                    </div>
                  {/if}
                </div>
              </div>
            {/each}
          {/if}
        </div>
      </div>
    {/if}

    <!-- ÁREA CENTRAL: CONTENEDOR LEAFLET + BANNERS FLOTANTES + INSPECTOR DERECHO -->
    <div class={`flex-1 relative min-w-0 min-h-0 ${
      baseLayerStyle === 'satellite' || baseLayerStyle === 'dark' ? 'map-dark-labels' : 'map-light-labels'
    }`}>
      <div bind:this={mapContainerEl} class="absolute inset-0 z-0"></div>

      <!-- Banner flotante de modo colocación de colonia -->
      {#if placingColoniaName}
        <div class="absolute top-3 left-1/2 -translate-x-1/2 z-[1000] max-w-[calc(100%-1.5rem)] px-3 sm:px-4 py-2 rounded-xl bg-[#0080FF] text-white shadow-xl border border-white/25 flex flex-wrap justify-center items-center gap-2 sm:gap-3 text-xs font-bold text-center">
          <span>Haz clic sobre el mapa para ubicar: <u>{placingColoniaName}</u></span>
          <button
            type="button"
            onclick={() => { placingColoniaName = null; placingColoniaBaseName = null; }}
            class="px-2 py-0.5 rounded bg-black/25 hover:bg-black/40 cursor-pointer"
          >
            Cancelar
          </button>
        </div>
      {/if}

      <!-- Banner flotante cuando se está editando vértices de un polígono -->
      {#if editingSectorId}
        <div class="absolute top-3 left-1/2 -translate-x-1/2 z-[1000] max-w-[calc(100%-1.5rem)] px-3 sm:px-4 py-2 rounded-xl bg-slate-900/95 text-white shadow-2xl border border-emerald-500/50 flex flex-wrap justify-center items-center gap-2 sm:gap-3 text-xs">
          <span class="font-bold text-emerald-300">
            Editando vértices de {selectedSector?.name}
          </span>
          <label class="flex items-center gap-1.5 text-[11px] text-slate-300 cursor-pointer">
            <input type="checkbox" bind:checked={autoAssignOnGeometrySave} class="rounded text-emerald-500" />
            Auto-sectorizar pines dentro
          </label>
          <button
            type="button"
            onclick={saveEditedGeometry}
            disabled={savingGeometry}
            class="px-3 py-1 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-white font-bold transition cursor-pointer"
          >
            {savingGeometry ? 'Guardando...' : 'Guardar Polígono'}
          </button>
          <button
            type="button"
            onclick={cancelEditGeometry}
            class="px-2.5 py-1 rounded-lg bg-slate-700 hover:bg-slate-600 text-slate-200 font-bold cursor-pointer"
          >
            Cancelar
          </button>
        </div>
      {/if}

      <!-- Leyenda flotante de Mapa de Calor / Ayuda de Zoom -->
      {#if colorMode === 'heatmap_density'}
        <div class={`absolute bottom-4 left-4 z-[900] px-3 py-2 rounded-xl border shadow-xl backdrop-blur-md text-[11px] space-y-1 ${
          isDarkMode ? 'bg-[#080d1a]/90 border-slate-700 text-slate-200' : 'bg-white/90 border-slate-300 text-slate-800'
        }`}>
          <div class="font-bold flex items-center gap-2">
            <span>Concentración de OTs</span>
            {#if activeTypeFilterCount > 0}
              <span class="px-1.5 py-0.5 rounded bg-rose-500/20 text-rose-300 text-[10px] font-bold">
                Filtrado ({activeTypeFilterCount})
              </span>
            {/if}
          </div>
          <div class="flex items-center gap-2 text-[10px] text-slate-400">
            <span>Baja</span>
            <div class="w-28 h-2 rounded-full" style="background: linear-gradient(90deg, #0ea5e9, #10b981, #f59e0b, #dc2626);"></div>
            <span>Alta</span>
          </div>
        </div>
      {:else if pinDisplayMode === 'auto' && currentZoom < PIN_AUTO_DETAIL_ZOOM}
        <div class={`pointer-events-none absolute bottom-4 left-4 z-[900] px-2.5 py-1 rounded-lg border text-[10px] font-semibold backdrop-blur-sm ${
          isDarkMode ? 'bg-[#080d1a]/80 border-slate-800 text-slate-300' : 'bg-white/85 border-slate-300 text-slate-700'
        }`}>
          Vista general · Acerca el mapa (z{PIN_AUTO_DETAIL_ZOOM}+) o selecciona un sector para ver colonias
        </div>
      {/if}

      <!-- Panel flotante de Despacho Cercano por Coordenada -->
      {#if locateResult && !selectedSector}
        <div class={`absolute sm:top-3 sm:right-3 max-sm:bottom-2 max-sm:left-2 max-sm:right-2 max-sm:w-auto max-sm:max-h-[55%] z-[950] w-96 sm:max-w-[calc(100%-24px)] sm:max-h-[calc(100%-24px)] overflow-y-auto rounded-2xl border shadow-2xl p-3.5 sm:p-4 space-y-3 backdrop-blur-md ${
          isDarkMode
            ? 'bg-[#080d1a]/95 border-amber-500/40 text-slate-100'
            : 'bg-white/95 border-amber-400 text-slate-900'
        }`}>
          <div class="flex items-start justify-between gap-2 pb-2 border-b border-slate-700/50">
            <div>
              <div class="flex items-center gap-2">
                <span class="px-1.5 py-0.5 rounded bg-amber-500 text-slate-950 text-[10px] font-black">TEC</span>
                <h4 class="text-sm font-black tracking-tight">Despacho Cercano al Punto</h4>
              </div>
              <p class="text-[11px] font-mono text-slate-400 mt-0.5">
                {locateResult.latitude.toFixed(6)}, {locateResult.longitude.toFixed(6)}
              </p>
            </div>
            <button
              type="button"
              onclick={clearLocatedCoordinate}
              class="p-1 rounded-lg text-slate-400 hover:text-white hover:bg-slate-800 cursor-pointer"
              title="Limpiar punto y cerrar"
            >
              <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"/></svg>
            </button>
          </div>

          <!-- Sector detectado por punto-en-polígono -->
          {#if locateResult.matched_sector}
            {@const ms = locateResult.matched_sector}
            <div class="p-2.5 rounded-xl bg-emerald-500/10 border border-emerald-500/35 flex items-center justify-between gap-2 text-xs">
              <div class="min-w-0">
                <div class="text-[10px] font-bold uppercase text-emerald-400">Dentro del sector poligonal</div>
                <div class="font-black truncate flex items-center gap-1.5 mt-0.5">
                  <span class="w-2.5 h-2.5 rounded-full flex-shrink-0" style="background-color: {sanitizeHexColor(ms.color_hex, '#10B981')}"></span>
                  <span class="truncate">{ms.name}</span>
                </div>
                <div class="text-[10px] text-slate-400">{ms.base_name}</div>
              </div>
              <button
                type="button"
                onclick={() => {
                  const foundSec = overview?.sectors.find(s => s.id === ms.id);
                  if (foundSec) focusSector(foundSec);
                }}
                class="px-2.5 py-1 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-white text-[11px] font-bold flex-shrink-0 cursor-pointer"
              >
                Ver Sector
              </button>
            </div>
          {:else}
            <div class="p-2.5 rounded-xl bg-amber-500/10 border border-amber-500/35 text-xs space-y-1">
              <div class="text-[10px] font-bold uppercase text-amber-400">Fuera de polígonos de cobertura</div>
              {#if locateResult.nearest_sectors.length > 0}
                <div class="text-[11px] text-slate-300">
                  Más cercano: <strong>{locateResult.nearest_sectors[0].name}</strong> ({formatDistanceLabel(locateResult.nearest_sectors[0].distance_km)} del centroide)
                </div>
              {/if}
            </div>
          {/if}

          <!-- Colonias pineadas más cercanas -->
          {#if locateResult.nearest_colonias.length > 0}
            <div class="space-y-1">
              <div class="text-[10px] font-bold uppercase text-slate-400">Colonias más cercanas</div>
              <div class="flex flex-wrap gap-1">
                {#each locateResult.nearest_colonias as nc (nc.colonia_name)}
                  <button
                    type="button"
                    onclick={() => {
                      if (map) map.setView([nc.latitude, nc.longitude], 15);
                    }}
                    class={`px-2 py-1 rounded-lg border text-[10px] font-semibold transition cursor-pointer ${
                      isDarkMode ? 'bg-slate-900/90 border-slate-700 hover:border-[#0080FF] text-slate-200' : 'bg-slate-50 border-slate-300 hover:border-[#0080FF]'
                    }`}
                  >
                    <span>{nc.colonia_name}</span>
                    <span class="text-amber-400 font-mono ml-1">{formatDistanceLabel(nc.distance_km)}</span>
                    <span class="text-[#0080FF] font-mono ml-1">({nc.open_orders} ab.)</span>
                  </button>
                {/each}
              </div>
            </div>
          {/if}

          <!-- Listado de OTs cercanas ordenadas por sector y cercanía de colonia -->
          <div class="space-y-1.5 pt-2 border-t border-slate-700/50">
            <div class="flex items-center justify-between text-[10px] font-bold uppercase text-slate-400">
              <span>OTs Disponibles en Zona ({locateResult.nearby_orders.length})</span>
              <span class="text-slate-500">{coordStatusScope === 'OPEN' ? 'Solo Abiertas' : 'Todas'}</span>
            </div>

            {#if locateResult.nearby_orders.length === 0}
              <p class="text-[11px] text-slate-400 py-3 text-center">
                No se encontraron OTs con los filtros actuales en este sector ni en colonias cercanas.
              </p>
            {:else}
              <div class="space-y-1.5 max-h-72 overflow-y-auto pr-1">
                {#each locateResult.nearby_orders as ord (ord.id)}
                  <button
                    type="button"
                    onclick={() => onOpenOrder?.(ord.id, ord.customer_code, ord.sequential)}
                    class={`w-full text-left p-2 rounded-xl border transition cursor-pointer space-y-1 ${
                      isDarkMode
                        ? 'bg-slate-900/80 border-slate-800 hover:border-[#0080FF]'
                        : 'bg-slate-50 border-slate-200 hover:border-[#0080FF]'
                    }`}
                  >
                    <div class="flex items-center justify-between gap-2 text-[11px]">
                      <span class="font-black font-mono text-[#0080FF]">
                        {ord.customer_code}-{ord.sequential}
                      </span>
                      <div class="flex items-center gap-1 flex-shrink-0">
                        {#if ord.colonia_distance_km != null}
                          <span class="px-1.5 py-0.5 rounded bg-amber-500/15 text-amber-300 font-mono text-[10px] font-bold">
                            ~{formatDistanceLabel(ord.colonia_distance_km)}
                          </span>
                        {/if}
                        <span class={`px-1.5 py-0.5 rounded text-[10px] font-bold ${
                          ord.scheduled_technician_name
                            ? 'bg-sky-500/15 text-sky-300'
                            : 'bg-emerald-500/15 text-emerald-300'
                        }`}>
                          {ord.scheduled_technician_name ? ord.scheduled_technician_name : 'Sin técnico'}
                        </span>
                      </div>
                    </div>
                    <div class="text-xs font-bold truncate">{ord.customer_name}</div>
                    <div class="flex flex-wrap items-center gap-1.5 text-[10px] text-slate-400">
                      <span class="px-1.5 py-0.5 rounded bg-slate-800 text-slate-200 font-semibold">{ord.order_type}</span>
                      {#if ord.colonia}
                        <span class="truncate">{ord.colonia}</span>
                      {/if}
                      {#if ord.nap}
                        <span class="font-mono text-sky-400">NAP: {ord.nap}</span>
                      {/if}
                    </div>
                    {#if ord.address_detail}
                      <div class="text-[10px] text-slate-500 line-clamp-1">{ord.address_detail}</div>
                    {/if}
                  </button>
                {/each}
              </div>
            {/if}
          </div>
        </div>
      {/if}

      <!-- Tarjeta Inspector Flotante Derecha cuando hay un Sector seleccionado -->
      {#if selectedSector}
        <div class={`absolute sm:top-3 sm:right-3 max-sm:bottom-2 max-sm:left-2 max-sm:right-2 max-sm:w-auto max-sm:max-h-[55%] z-[950] w-80 sm:max-w-[calc(100%-24px)] sm:max-h-[calc(100%-24px)] overflow-y-auto rounded-2xl border shadow-2xl p-3.5 sm:p-4 space-y-3 backdrop-blur-md ${
          isDarkMode
            ? 'bg-[#080d1a]/95 border-slate-700 text-slate-100'
            : 'bg-white/95 border-slate-300 text-slate-900'
        }`}>
          <div class="flex items-start justify-between gap-2 pb-2 border-b border-slate-700/50">
            <div>
              <div class="flex items-center gap-2">
                <span
                  class="w-3.5 h-3.5 rounded-full border border-white/40"
                  style="background-color: {sanitizeHexColor(selectedSector.color_hex, '#0080FF')}"
                ></span>
                <h4 class="text-sm font-black tracking-tight">{selectedSector.name}</h4>
              </div>
              <p class="text-[11px] text-slate-400 mt-0.5">
                Base: <strong class="text-[#0080FF]">{selectedSector.base_name}</strong>
              </p>
            </div>
            <button
              type="button"
              onclick={closeSectorInspector}
              class="p-1 rounded-lg text-slate-400 hover:text-white hover:bg-slate-800 cursor-pointer"
              title="Cerrar inspector"
            >
              <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"/></svg>
            </button>
          </div>

          <!-- Métricas del sector -->
          <div class="grid grid-cols-3 gap-1.5 text-center text-[11px]">
            <div class="p-2 rounded-xl bg-blue-500/10 border border-blue-500/25">
              <div class="font-black font-mono text-sm text-[#0080FF]">{selectedSector.total_orders}</div>
              <div class="text-[10px] text-slate-400">OTs Total</div>
            </div>
            <div class="p-2 rounded-xl bg-amber-500/10 border border-amber-500/25">
              <div class="font-black font-mono text-sm text-amber-400">{selectedSector.open_orders}</div>
              <div class="text-[10px] text-slate-400">Abiertas</div>
            </div>
            <div class="p-2 rounded-xl bg-emerald-500/10 border border-emerald-500/25">
              <div class="font-black font-mono text-sm text-emerald-400">{selectedSector.executed_orders}</div>
              <div class="text-[10px] text-slate-400">Ejecutadas</div>
            </div>
          </div>

          <div class="grid grid-cols-3 gap-1.5 text-center text-[10px] font-mono">
            <button
              type="button"
              onclick={() => openSectorDrilldownFromCard('INSTALACION')}
              class="py-1 rounded-lg bg-sky-500/10 text-sky-400 hover:bg-sky-500 hover:text-white transition cursor-pointer font-bold"
            >
              {selectedSector.installations_count} Inst.
            </button>
            <button
              type="button"
              onclick={() => openSectorDrilldownFromCard('REPARACION')}
              class="py-1 rounded-lg bg-amber-500/10 text-amber-400 hover:bg-amber-500 hover:text-white transition cursor-pointer font-bold"
            >
              {selectedSector.repairs_count} Rep.
            </button>
            <button
              type="button"
              onclick={() => openSectorDrilldownFromCard('DESCONEXION_POR_RETIRO')}
              class="py-1 rounded-lg bg-rose-500/10 text-rose-400 hover:bg-rose-500 hover:text-white transition cursor-pointer font-bold"
            >
              {selectedSector.retiros_count} Ret.
            </button>
          </div>

          <div class="flex items-center gap-2">
            <button
              type="button"
              onclick={() => openSectorDrilldownFromCard(undefined)}
              class="flex-1 py-2 rounded-xl bg-[#0080FF] hover:bg-sky-500 text-white text-xs font-bold transition cursor-pointer"
            >
              Ver OTs del Sector
            </button>
            {#if canEditMap}
              <button
                type="button"
                onclick={() => startEditGeometry(selectedSector!)}
                class="px-3 py-2 rounded-xl bg-emerald-600/20 hover:bg-emerald-600 text-emerald-300 hover:text-white border border-emerald-500/40 text-xs font-bold transition cursor-pointer"
              >
                {selectedSector.polygon_geojson ? 'Editar Forma' : 'Dibujar Forma'}
              </button>
            {/if}
          </div>

          {#if canEditMap}
            <!-- Formulario edición nombre, color y opacidad -->
            <form onsubmit={handleSaveSectorMeta} class="space-y-2.5 pt-2 border-t border-slate-700/50 text-xs">
              <div>
                <span class="block text-[10px] font-bold text-slate-400 uppercase mb-1">Nombre</span>
                <input
                  type="text"
                  bind:value={editName}
                  class={`w-full px-2.5 py-1.5 rounded-lg border text-xs ${
                    isDarkMode ? 'bg-slate-900 border-slate-700 text-white' : 'bg-slate-50 border-slate-300 text-slate-900'
                  }`}
                />
              </div>

              <div class="grid grid-cols-2 gap-2">
                <div>
                  <span class="block text-[10px] font-bold text-slate-400 uppercase mb-1">Base</span>
                  <select
                    bind:value={editBaseId}
                    class={`w-full px-2 py-1.5 rounded-lg border text-xs ${
                      isDarkMode ? 'bg-slate-900 border-slate-700 text-white' : 'bg-slate-50 border-slate-300 text-slate-900'
                    }`}
                  >
                    {#each bases as b}
                      <option value={b.id}>{b.name}</option>
                    {/each}
                  </select>
                </div>
                <div>
                  <span class="block text-[10px] font-bold text-slate-400 uppercase mb-1">
                    Opacidad ({Math.round(editOpacity * 100)}%)
                  </span>
                  <input
                    type="range"
                    min="0.15"
                    max="0.75"
                    step="0.05"
                    bind:value={editOpacity}
                    class="w-full accent-[#0080FF] mt-1.5"
                  />
                </div>
              </div>

              <div>
                <span class="block text-[10px] font-bold text-slate-400 uppercase mb-1">Color del Polígono</span>
                <div class="flex flex-wrap items-center gap-1.5">
                  {#each COLOR_SWATCHES as sw}
                    <button
                      type="button"
                      onclick={() => editColor = sw}
                      class={`w-5 h-5 rounded-md border transition cursor-pointer ${
                        editColor.toUpperCase() === sw.toUpperCase() ? 'ring-2 ring-white scale-110' : 'border-white/25'
                      }`}
                      style="background-color: {sw}"
                      title={sw}
                    ></button>
                  {/each}
                  <input
                    type="color"
                    bind:value={editColor}
                    class="w-6 h-6 rounded border-0 bg-transparent cursor-pointer"
                    title="Color personalizado"
                  />
                </div>
              </div>

              <button
                type="submit"
                disabled={savingSectorMeta}
                class="w-full py-1.5 rounded-lg bg-slate-800 hover:bg-slate-700 text-white font-bold transition cursor-pointer"
              >
                {savingSectorMeta ? 'Guardando...' : 'Guardar Propiedades'}
              </button>
            </form>
          {/if}

          <!-- Colonias vinculadas al sector -->
          <div class="pt-2 border-t border-slate-700/50 space-y-1.5">
            <div class="text-[10px] font-bold uppercase text-slate-400">
              Colonias Vinculadas ({selectedSector.linked_colonias.length})
            </div>
            {#if selectedSector.linked_colonias.length === 0}
              <p class="text-[11px] text-slate-500">
                Aún no hay colonias vinculadas. Ubica pines desde la pestaña "Colonias" para auto-asignarlas al polígono.
              </p>
            {:else}
              <div class="flex flex-wrap gap-1 max-h-24 overflow-y-auto">
                {#each selectedSector.linked_colonias as colName}
                  <button
                    type="button"
                    onclick={() => openColoniaDrilldownFromCard(colName)}
                    class="px-2 py-0.5 rounded bg-slate-800/80 hover:bg-[#0080FF] text-[10px] text-slate-200 hover:text-white transition cursor-pointer"
                  >
                    {colName}
                  </button>
                {/each}
              </div>
            {/if}
          </div>

          {#if canEditMap}
            <div class="pt-2 border-t border-slate-700/50 flex justify-end">
              {#if confirmDeleteId === selectedSector.id}
                <div class="flex items-center gap-2 text-[11px]">
                  <span class="text-rose-400 font-bold">¿Eliminar?</span>
                  <button
                    type="button"
                    onclick={() => handleDeleteSector(selectedSector!)}
                    class="px-2.5 py-1 rounded bg-rose-600 text-white font-bold cursor-pointer"
                  >
                    Sí, borrar
                  </button>
                  <button
                    type="button"
                    onclick={() => confirmDeleteId = null}
                    class="px-2 py-1 rounded bg-slate-700 text-slate-200 cursor-pointer"
                  >
                    No
                  </button>
                </div>
              {:else}
                <button
                  type="button"
                  onclick={() => confirmDeleteId = selectedSector!.id}
                  class="text-[11px] text-rose-400 hover:underline font-semibold cursor-pointer"
                >
                  Eliminar Sector
                </button>
              {/if}
            </div>
          {/if}
        </div>
      {/if}
    </div>
  </div>
</div>

<!-- MODAL: NUEVO SECTOR DIBUJADO EN MAPA -->
{#if isNewSectorModalOpen}
  <ModalShell
    zIndexClass="z-[2000]"
    backdropClass="fixed inset-0 z-[2000] flex items-center justify-center p-4 bg-black/75 backdrop-blur-sm"
  >
    <form
      onsubmit={handleSaveNewSector}
      class={`w-full max-w-md rounded-2xl border p-5 shadow-2xl space-y-4 ${
        isDarkMode ? 'bg-[#0f172a] border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-900'
      }`}
    >
      <div class="flex items-center justify-between pb-2 border-b border-slate-700/60">
        <h3 class="text-base font-black">Guardar Nuevo Sector Poligonal</h3>
        <button
          type="button"
          onclick={() => { isNewSectorModalOpen = false; pendingNewGeoJson = null; }}
          class="text-slate-400 hover:text-white cursor-pointer"
        >
          ✕
        </button>
      </div>

      <div class="space-y-3 text-xs">
        <div>
          <span class="block font-bold text-slate-400 mb-1">Nombre del Sector *</span>
          <input
            type="text"
            required
            bind:value={newSectorName}
            placeholder="Ej. SPS-S14, SECTOR NORTE..."
            class={`w-full px-3 py-2 rounded-lg border ${
              isDarkMode ? 'bg-slate-900 border-slate-700 text-white' : 'bg-slate-50 border-slate-300'
            }`}
          />
        </div>

        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div>
            <span class="block font-bold text-slate-400 mb-1">Base Operativa *</span>
            <select
              bind:value={newSectorBaseId}
              class={`w-full px-3 py-2 rounded-lg border ${
                isDarkMode ? 'bg-slate-900 border-slate-700 text-white' : 'bg-slate-50 border-slate-300'
              }`}
            >
              {#each bases as b}
                <option value={b.id}>{b.name}</option>
              {/each}
            </select>
          </div>
          <div>
            <span class="block font-bold text-slate-400 mb-1">Código</span>
            <input
              type="text"
              bind:value={newSectorCode}
              placeholder="Ej. SPS-S14"
              class={`w-full px-3 py-2 rounded-lg border ${
                isDarkMode ? 'bg-slate-900 border-slate-700 text-white' : 'bg-slate-50 border-slate-300'
              }`}
            />
          </div>
        </div>

        <div>
          <span class="block font-bold text-slate-400 mb-1">Color del Polígono</span>
          <div class="flex flex-wrap items-center gap-1.5">
            {#each COLOR_SWATCHES as sw}
              <button
                type="button"
                onclick={() => newSectorColor = sw}
                class={`w-6 h-6 rounded-lg border transition cursor-pointer ${
                  newSectorColor.toUpperCase() === sw.toUpperCase() ? 'ring-2 ring-white scale-110' : 'border-white/25'
                }`}
                style="background-color: {sw}"
                title={sw}
                aria-label={`Color ${sw}`}
              ></button>
            {/each}
            <input type="color" bind:value={newSectorColor} class="w-7 h-7 bg-transparent cursor-pointer" />
          </div>
        </div>

        <div>
          <span class="block font-bold text-slate-400 mb-1">Descripción (opcional)</span>
          <input
            type="text"
            bind:value={newSectorDescription}
            placeholder="Referencias de cobertura..."
            class={`w-full px-3 py-2 rounded-lg border ${
              isDarkMode ? 'bg-slate-900 border-slate-700 text-white' : 'bg-slate-50 border-slate-300'
            }`}
          />
        </div>

        <label class="flex items-center gap-2 text-xs cursor-pointer pt-1">
          <input type="checkbox" bind:checked={newSectorAutoAssign} class="rounded text-[#0080FF]" />
          <span>Auto-sectorizar colonias ubicadas dentro de este polígono</span>
        </label>
      </div>

      <div class="flex items-center justify-end gap-2 pt-2 border-t border-slate-700/60">
        <button
          type="button"
          onclick={() => { isNewSectorModalOpen = false; pendingNewGeoJson = null; }}
          class="px-4 py-2 rounded-xl bg-slate-800 hover:bg-slate-700 text-xs font-bold text-slate-200 cursor-pointer"
        >
          Cancelar
        </button>
        <button
          type="submit"
          disabled={creatingSector}
          class="px-4 py-2 rounded-xl bg-[#0080FF] hover:bg-sky-500 text-xs font-bold text-white cursor-pointer"
        >
          {creatingSector ? 'Guardando...' : 'Guardar Sector'}
        </button>
      </div>
    </form>
  </ModalShell>
{/if}

<!-- MODAL: IMPORTAR KML / KMZ (GOOGLE MY MAPS) -->
{#if isImportModalOpen}
  <ModalShell
    zIndexClass="z-[2000]"
    backdropClass="fixed inset-0 z-[2000] flex items-center justify-center p-4 bg-black/75 backdrop-blur-sm"
    panelClass={`w-full max-w-lg rounded-2xl border p-5 shadow-2xl space-y-4 ${
      isDarkMode ? 'bg-[#0f172a] border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-900'
    }`}
  >
      <div class="flex items-center justify-between pb-2 border-b border-slate-700/60">
        <div>
          <h3 class="text-base font-black">Importar Cobertura KML / KMZ (Google My Maps)</h3>
          <p class="text-xs text-slate-400 mt-0.5">
            Soporta polígonos simples, MultiGeometry y colores originales de My Maps.
          </p>
        </div>
        <button
          type="button"
          onclick={() => isImportModalOpen = false}
          class="text-slate-400 hover:text-white cursor-pointer"
        >
          ✕
        </button>
      </div>

      <div class="space-y-3 text-xs">
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div>
            <span class="block font-bold text-slate-400 mb-1">Base Destino por Defecto</span>
            <select
              bind:value={importBaseId}
              class={`w-full px-3 py-2 rounded-lg border ${
                isDarkMode ? 'bg-slate-900 border-slate-700 text-white' : 'bg-slate-50 border-slate-300'
              }`}
            >
              {#each bases as b}
                <option value={b.id}>{b.name} ({b.code})</option>
              {/each}
            </select>
          </div>
          <div class="space-y-1.5 pt-4">
            <label class="flex items-center gap-2 cursor-pointer">
              <input type="checkbox" bind:checked={importOverwrite} class="rounded text-[#0080FF]" />
              <span>Actualizar si el sector ya existe</span>
            </label>
            <label class="flex items-center gap-2 cursor-pointer">
              <input type="checkbox" bind:checked={importAutoMatchPrefix} class="rounded text-[#0080FF]" />
              <span>Detectar Base por prefijo (SPS-, etc.)</span>
            </label>
            <label class="flex items-center gap-2 cursor-pointer">
              <input type="checkbox" bind:checked={importAutoAssignPins} class="rounded text-[#0080FF]" />
              <span>Auto-sectorizar pines de colonias dentro</span>
            </label>
          </div>
        </div>

        {#if docsKmlFiles.length > 0}
          <div class="p-3 rounded-xl border border-emerald-500/35 bg-emerald-500/10 space-y-2">
            <div class="font-bold text-emerald-300 text-[11px] uppercase tracking-wider">
              Archivos detectados en carpeta docs/
            </div>
            {#each docsKmlFiles as df}
              <div class="flex items-center justify-between gap-2 bg-black/25 px-3 py-2 rounded-lg">
                <div class="min-w-0 flex-1">
                  <div class="font-bold text-white truncate" title={df.filename}>{df.filename}</div>
                  <div class="text-[10px] text-slate-400 font-mono">
                    {(df.size_bytes / 1024).toFixed(1)} KB
                  </div>
                </div>
                <button
                  type="button"
                  onclick={() => handleImportDocsKmlFile(df.filename)}
                  disabled={importingKml}
                  class="px-3 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-white font-bold transition cursor-pointer shrink-0"
                >
                  {importingKml ? 'Importando...' : 'Cargar Mapa'}
                </button>
              </div>
            {/each}
          </div>
        {/if}

        <form onsubmit={handleUploadKmlFile} class="p-3 rounded-xl border border-slate-700/80 space-y-3">
          <div class="font-bold text-slate-300">O subir otro archivo .KML / .KMZ desde tu equipo:</div>
          <input
            type="file"
            accept=".kml,.kmz"
            onchange={(ev) => {
              const target = ev.currentTarget as HTMLInputElement;
              selectedKmlFile = target.files?.[0] ?? null;
            }}
            class="block w-full text-xs text-slate-300 file:mr-3 file:py-1.5 file:px-3 file:rounded-lg file:border-0 file:bg-[#0080FF] file:text-white file:font-bold hover:file:bg-sky-500 cursor-pointer"
          />
          <div class="flex justify-end gap-2">
            <button
              type="button"
              onclick={() => isImportModalOpen = false}
              class="px-4 py-2 rounded-xl bg-slate-800 hover:bg-slate-700 text-slate-200 font-bold cursor-pointer"
            >
              Cerrar
            </button>
            <button
              type="submit"
              disabled={importingKml || !selectedKmlFile}
              class="px-4 py-2 rounded-xl bg-[#0080FF] hover:bg-sky-500 disabled:opacity-50 text-white font-bold cursor-pointer"
            >
              {importingKml ? 'Procesando...' : 'Subir e Importar'}
            </button>
          </div>
        </form>
      </div>
  </ModalShell>
{/if}

<style>
  :global(.leaflet-container img.leaflet-tile) {
    max-width: none !important;
    max-height: none !important;
  }
  :global(.leaflet-tooltip.jantrar-sector-label) {
    background: transparent;
    border: none;
    box-shadow: none;
    font-size: 11px;
    font-weight: 900;
    letter-spacing: 0.02em;
    padding: 0;
    pointer-events: none;
  }
  :global(.map-light-labels .leaflet-tooltip.jantrar-sector-label) {
    color: #0f172a;
    text-shadow:
      -1px -1px 0 rgba(255, 255, 255, 0.92),
      1px -1px 0 rgba(255, 255, 255, 0.92),
      -1px 1px 0 rgba(255, 255, 255, 0.92),
      1px 1px 0 rgba(255, 255, 255, 0.92),
      0 1px 4px rgba(255, 255, 255, 0.9);
  }
  :global(.map-dark-labels .leaflet-tooltip.jantrar-sector-label) {
    color: #f8fafc;
    text-shadow:
      -1px -1px 0 rgba(2, 6, 23, 0.95),
      1px -1px 0 rgba(2, 6, 23, 0.95),
      -1px 1px 0 rgba(2, 6, 23, 0.95),
      1px 1px 0 rgba(2, 6, 23, 0.95),
      0 2px 6px rgba(0, 0, 0, 0.95);
  }
  :global(.jantrar-pin-icon-wrap),
  :global(.jantrar-coord-icon-wrap) {
    background: transparent;
    border: none;
  }
  :global(.jantrar-pin-chip) {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 7px;
    border-radius: 9999px;
    border: 2px solid #38bdf8;
    background: rgba(15, 23, 42, 0.92);
    color: #f8fafc;
    font-size: 10px;
    font-weight: 800;
    line-height: 1.2;
    white-space: nowrap;
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.45);
    transform: translate(-50%, -50%);
  }
  :global(.jantrar-pin-chip-dot) {
    width: 7px;
    height: 7px;
    border-radius: 9999px;
    flex-shrink: 0;
  }
  :global(.jantrar-coord-pin) {
    width: 34px;
    height: 34px;
    border-radius: 9999px;
    background: rgba(245, 158, 11, 0.25);
    border: 2px solid #f59e0b;
    display: flex;
    align-items: center;
    justify-content: center;
    box-shadow: 0 0 14px rgba(245, 158, 11, 0.7);
  }
  :global(.jantrar-coord-pin-core) {
    background: #f59e0b;
    color: #0f172a;
    font-size: 9px;
    font-weight: 900;
    padding: 2px 4px;
    border-radius: 9999px;
    letter-spacing: 0.03em;
  }
</style>
