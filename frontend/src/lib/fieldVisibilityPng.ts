import { formatIsoDate } from './dateFormat';
import {
  formatFieldVisibilityPlan,
  getLocalDateSlug,
  groupFieldVisibilityByCompanyAndTech,
  sanitizeSlugForFilename,
  wrapTextToLines,
  type FieldVisibilityViewMode,
} from './fieldVisibilityUtils';
import type { FieldVisibilityOrderRow } from './types';

export interface FieldVisibilityPngOptions {
  appName: string;
  brandSubtitle: string;
  logoUrl?: string;
  filtersLabel: string;
  generatedAtLabel: string;
  mode: FieldVisibilityViewMode;
  orders: FieldVisibilityOrderRow[];
  totalOrders: number;
  totalTechnicians: number;
  totalCompanies: number;
  filenamePrefix?: string;
  signal?: AbortSignal;
}

export interface GeneratedPngFile {
  filename: string;
  blob: Blob;
}

const CANVAS_W = 1440;
const MARGIN_X = 16;
const CONTENT_W = CANVAS_W - MARGIN_X * 2;
const HEADER_H = 56;
const FOOTER_H = 10;
const MAX_PAGE_H = 5600; // Hasta ~180 OTs en 1 PNG; con scale=2 equivale a 11200px reales, seguro en navegadores
const RENDER_SCALE = 2;
export const MAX_FIELD_VISIBILITY_PNG_PAGES = 25;

function createPngAbortError(): Error {
  const err = new Error('Generación de imagen PNG cancelada.');
  err.name = 'AbortError';
  return err;
}

export function isPngGenerationAbortError(err: unknown): boolean {
  return Boolean(
    err &&
      typeof err === 'object' &&
      ('name' in err ? (err as { name?: string }).name === 'AbortError' : false)
  );
}

function ensurePngNotAborted(signal?: AbortSignal) {
  if (signal?.aborted) {
    throw createPngAbortError();
  }
}

function yieldToMainThread(): Promise<void> {
  if (typeof window === 'undefined') return Promise.resolve();
  return new Promise((resolve) => window.setTimeout(resolve, 0));
}

function releaseCanvas(canvas: HTMLCanvasElement) {
  canvas.width = 0;
  canvas.height = 0;
}

function loadImageOptional(src?: string): Promise<HTMLImageElement | null> {
  if (!src || typeof Image === 'undefined') return Promise.resolve(null);
  return new Promise((resolve) => {
    const img = new Image();
    img.crossOrigin = 'anonymous';
    const timer = window.setTimeout(() => resolve(null), 2000);
    img.onload = () => {
      window.clearTimeout(timer);
      resolve(img);
    };
    img.onerror = () => {
      window.clearTimeout(timer);
      resolve(null);
    };
    img.src = src;
  });
}

function drawRoundRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number
) {
  const rad = Math.min(r, w / 2, h / 2);
  ctx.beginPath();
  ctx.moveTo(x + rad, y);
  ctx.arcTo(x + w, y, x + w, y + h, rad);
  ctx.arcTo(x + w, y + h, x, y + h, rad);
  ctx.arcTo(x, y + h, x, y, rad);
  ctx.arcTo(x, y, x + w, y, rad);
  ctx.closePath();
}

function fillPill(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  text: string,
  bg: string,
  fg: string,
  maxW?: number,
  font = '600 10.5px Inter, "Plus Jakarta Sans", system-ui, sans-serif',
  ph = 19
) {
  ctx.save();
  ctx.font = font;
  const label = maxW
    ? wrapTextToLines(text, Math.max(24, maxW - 14), (s) => ctx.measureText(s).width, 1)[0]
    : text;
  const tw = ctx.measureText(label).width;
  const pw = Math.min(maxW ?? tw + 14, tw + 14);
  ctx.fillStyle = bg;
  drawRoundRect(ctx, x, y, pw, ph, ph / 2);
  ctx.fill();
  ctx.fillStyle = fg;
  ctx.textBaseline = 'middle';
  ctx.fillText(label, x + 7, y + ph / 2 + 0.5);
  ctx.restore();
}

function fillRightPill(
  ctx: CanvasRenderingContext2D,
  rightEdgeX: number,
  y: number,
  text: string,
  bg: string,
  fg: string,
  maxW?: number,
  font = '600 10.5px Inter, "Plus Jakarta Sans", system-ui, sans-serif',
  ph = 19
) {
  ctx.save();
  ctx.font = font;
  const label = maxW
    ? wrapTextToLines(text, Math.max(24, maxW - 14), (s) => ctx.measureText(s).width, 1)[0]
    : text;
  const tw = ctx.measureText(label).width;
  const pw = Math.min(maxW ?? tw + 14, tw + 14);
  const x = rightEdgeX - pw;
  ctx.fillStyle = bg;
  drawRoundRect(ctx, x, y, pw, ph, ph / 2);
  ctx.fill();
  ctx.fillStyle = fg;
  ctx.textBaseline = 'middle';
  ctx.fillText(label, x + 7, y + ph / 2 + 0.5);
  ctx.restore();
}

function createCanvasPage(height: number): {
  canvas: HTMLCanvasElement;
  ctx: CanvasRenderingContext2D;
} {
  const canvas = document.createElement('canvas');
  canvas.width = CANVAS_W * RENDER_SCALE;
  canvas.height = Math.ceil(height * RENDER_SCALE);
  try {
    const ctx = canvas.getContext('2d');
    if (!ctx) {
      throw new Error('No fue posible inicializar el lienzo 2D para generar PNG.');
    }
    ctx.scale(RENDER_SCALE, RENDER_SCALE);
    ctx.fillStyle = '#FFFFFF';
    ctx.fillRect(0, 0, CANVAS_W, height);
    return { canvas, ctx };
  } catch (err) {
    releaseCanvas(canvas);
    throw err;
  }
}

function drawPageHeader(
  ctx: CanvasRenderingContext2D,
  logoImg: HTMLImageElement | null,
  opts: FieldVisibilityPngOptions,
  pageIdx: number,
  totalPages: number
) {
  ctx.fillStyle = '#0F2942';
  ctx.fillRect(0, 0, CANVAS_W, HEADER_H);
  ctx.fillStyle = '#0080FF';
  ctx.fillRect(0, HEADER_H - 2, CANVAS_W, 2);

  const centerY = (HEADER_H - 2) / 2;
  let titleX = MARGIN_X;
  if (logoImg && logoImg.naturalWidth > 0) {
    ctx.fillStyle = '#FFFFFF';
    drawRoundRect(ctx, MARGIN_X, 9, 36, 36, 8);
    ctx.fill();
    ctx.save();
    drawRoundRect(ctx, MARGIN_X + 3, 12, 30, 30, 6);
    ctx.clip();
    ctx.drawImage(logoImg, MARGIN_X + 3, 12, 30, 30);
    ctx.restore();
    titleX = MARGIN_X + 48;
  }

  ctx.fillStyle = '#FFFFFF';
  ctx.font = '700 18.5px "Plus Jakarta Sans", Inter, system-ui, sans-serif';
  ctx.textBaseline = 'middle';
  ctx.fillText('Visibilidad de asignaciones en campo', titleX, centerY);

  ctx.fillStyle = '#CBD5E1';
  ctx.font = '500 11.5px Inter, system-ui, sans-serif';
  ctx.textAlign = 'right';
  const genText = `Generado: ${opts.generatedAtLabel}${totalPages > 1 ? ` · Pág. ${pageIdx + 1}/${totalPages}` : ''}`;
  ctx.fillText(genText, CANVAS_W - MARGIN_X, centerY);
  ctx.textAlign = 'left';
}

function drawPageFooter(
  _ctx: CanvasRenderingContext2D,
  _pageH: number,
  _pageIdx: number,
  _totalPages: number
) {
  // Margen inferior limpio para priorizar legibilidad y capacidad (~120+ OTs en una sola imagen)
}

function canvasToPngBlob(canvas: HTMLCanvasElement): Promise<Blob> {
  return new Promise((resolve, reject) => {
    canvas.toBlob(
      (blob) => {
        if (blob) resolve(blob);
        else reject(new Error('El navegador no pudo codificar la imagen PNG.'));
      },
      'image/png',
      1.0
    );
  });
}

function formatDateCell(row: FieldVisibilityOrderRow): string {
  return row.scheduled_date ? formatIsoDate(row.scheduled_date, 'Sin fecha') : 'Sin fecha';
}

async function renderFlatPages(
  logoImg: HTMLImageElement | null,
  opts: FieldVisibilityPngOptions,
  baseFilename: string
): Promise<GeneratedPngFile[]> {
  const cols = [
    { header: '#', w: 34, align: 'center' as const },
    { header: 'EMPRESA', w: 116, align: 'left' as const },
    { header: 'TÉCNICO ASIGNADO', w: 142, align: 'left' as const },
    { header: 'F. PROG.', w: 74, align: 'center' as const },
    { header: 'DÍAS / SIT.', w: 100, align: 'left' as const },
    { header: 'CÓDIGO · TICKET', w: 122, align: 'left' as const },
    { header: 'CLIENTE', w: 176, align: 'left' as const },
    { header: 'TIPO DE ORDEN', w: 142, align: 'left' as const },
    { header: 'PLAN / PAQUETE', w: 156, align: 'left' as const },
    { header: 'COLONIA · DIRECCIÓN · BASE', w: 246, align: 'left' as const },
  ];

  const rowH = 30;
  const tableHeaderH = 26;
  const topPad = 10;
  const maxBodyH = MAX_PAGE_H - HEADER_H - FOOTER_H - topPad - tableHeaderH - 8;
  const rowsPerPage = Math.max(20, Math.floor(maxBodyH / rowH));

  const chunks: FieldVisibilityOrderRow[][] = [];
  if (opts.orders.length === 0) {
    chunks.push([]);
  } else {
    for (let i = 0; i < opts.orders.length; i += rowsPerPage) {
      chunks.push(opts.orders.slice(i, i + rowsPerPage));
    }
  }

  if (chunks.length > MAX_FIELD_VISIBILITY_PNG_PAGES) {
    throw new Error(
      `La vista (${opts.orders.length} OTs) generaría ${chunks.length} imágenes PNG y supera el límite seguro de ${MAX_FIELD_VISIBILITY_PNG_PAGES} páginas. Filtra por empresa/técnico o descarga Excel.`
    );
  }

  const out: GeneratedPngFile[] = [];
  for (let pageIdx = 0; pageIdx < chunks.length; pageIdx++) {
    ensurePngNotAborted(opts.signal);
    const chunk = chunks[pageIdx];
    const displayRows = Math.max(chunk.length, 1);
    const pageH = HEADER_H + topPad + tableHeaderH + displayRows * rowH + 8 + FOOTER_H;
    const { canvas, ctx } = createCanvasPage(pageH);
    try {
      drawPageHeader(ctx, logoImg, opts, pageIdx, chunks.length);

      const startY = HEADER_H + topPad;

      // Encabezado de tabla compacto
      ctx.fillStyle = '#1E293B';
      drawRoundRect(ctx, MARGIN_X, startY, CONTENT_W, tableHeaderH, 6);
      ctx.fill();
      ctx.fillStyle = '#1E293B';
      ctx.fillRect(MARGIN_X, startY + tableHeaderH - 6, CONTENT_W, 6);

      ctx.fillStyle = '#F8FAFC';
      ctx.font = '700 10px Inter, system-ui, sans-serif';
      ctx.textBaseline = 'middle';
      let cx = MARGIN_X;
      for (const col of cols) {
        if (col.align === 'center') {
          ctx.textAlign = 'center';
          ctx.fillText(col.header, cx + col.w / 2, startY + tableHeaderH / 2);
          ctx.textAlign = 'left';
        } else {
          ctx.fillText(col.header, cx + 8, startY + tableHeaderH / 2);
        }
        cx += col.w;
      }

      let curY = startY + tableHeaderH;
      if (chunk.length === 0) {
        ctx.fillStyle = '#FFFFFF';
        ctx.fillRect(MARGIN_X, curY, CONTENT_W, rowH);
        ctx.strokeStyle = '#E2E8F0';
        ctx.strokeRect(MARGIN_X, curY, CONTENT_W, rowH);
        ctx.fillStyle = '#64748B';
        ctx.font = '500 12px Inter, system-ui, sans-serif';
        ctx.textAlign = 'center';
        ctx.fillText(
          'No hay órdenes asignadas en campo bajo los filtros actuales.',
          CANVAS_W / 2,
          curY + rowH / 2
        );
        ctx.textAlign = 'left';
      } else {
        const globalOffset = pageIdx * rowsPerPage;
        chunk.forEach((row, idx) => {
          const isOdd = idx % 2 === 1;
          ctx.fillStyle = isOdd ? '#F8FAFC' : '#FFFFFF';
          ctx.fillRect(MARGIN_X, curY, CONTENT_W, rowH);
          ctx.fillStyle = '#E2E8F0';
          ctx.fillRect(MARGIN_X, curY + rowH - 1, CONTENT_W, 1);

          let x = MARGIN_X;
          const midY = curY + rowH / 2;
          const pillY = curY + (rowH - 19) / 2;
          ctx.textBaseline = 'middle';

          // 1. #
          ctx.fillStyle = '#64748B';
          ctx.font = '600 10.5px Inter, system-ui, sans-serif';
          ctx.textAlign = 'center';
          ctx.fillText(String(globalOffset + idx + 1), x + cols[0].w / 2, midY);
          ctx.textAlign = 'left';
          x += cols[0].w;

          // 2. Empresa
          ctx.fillStyle = '#0F172A';
          ctx.font = '700 11px Inter, system-ui, sans-serif';
          const compTxt = wrapTextToLines(
            row.contractor_name || 'Empresa Propia',
            cols[1].w - 14,
            (s) => ctx.measureText(s).width,
            1
          )[0];
          ctx.fillText(compTxt, x + 7, midY);
          x += cols[1].w;

          // 3. Técnico
          ctx.fillStyle = '#1E293B';
          ctx.font = '600 11px Inter, system-ui, sans-serif';
          const techTxt = wrapTextToLines(
            row.scheduled_technician_name,
            cols[2].w - 14,
            (s) => ctx.measureText(s).width,
            1
          )[0];
          ctx.fillText(techTxt, x + 7, midY);
          x += cols[2].w;

          // 4. F. Prog
          ctx.fillStyle = '#0F2942';
          ctx.font = '600 10.5px Inter, system-ui, sans-serif';
          ctx.textAlign = 'center';
          ctx.fillText(formatDateCell(row), x + cols[3].w / 2, midY);
          ctx.textAlign = 'left';
          x += cols[3].w;

          // 5. Días / Situación
          const daysBg =
            row.days_elapsed >= 4 ? '#FEE2E2' : row.days_elapsed >= 2 ? '#FEF3C7' : '#D1FAE5';
          const daysFg =
            row.days_elapsed >= 4 ? '#B91C1C' : row.days_elapsed >= 2 ? '#92400E' : '#065F46';
          fillPill(
            ctx,
            x + 6,
            pillY,
            `${row.days_elapsed}d · ${row.mct_status_name || 'Campo'}`,
            daysBg,
            daysFg,
            cols[4].w - 12,
            '600 10px Inter, system-ui, sans-serif',
            19
          );
          x += cols[4].w;

          // 6. Código · Ticket
          ctx.fillStyle = '#0066CC';
          ctx.font = '700 11px Inter, system-ui, sans-serif';
          const codeTxt = wrapTextToLines(
            `${row.customer_code || '—'} · ${row.sequential || '—'}`,
            cols[5].w - 14,
            (s) => ctx.measureText(s).width,
            1
          )[0];
          ctx.fillText(codeTxt, x + 7, midY);
          x += cols[5].w;

          // 7. Cliente
          ctx.fillStyle = '#0F172A';
          ctx.font = '600 11px Inter, system-ui, sans-serif';
          const custTxt = wrapTextToLines(
            row.customer_name || 'Sin Nombre',
            cols[6].w - 14,
            (s) => ctx.measureText(s).width,
            1
          )[0];
          ctx.fillText(custTxt, x + 7, midY);
          x += cols[6].w;

          // 8. Tipo de Orden
          fillPill(
            ctx,
            x + 6,
            pillY,
            row.order_type,
            '#E0F2FE',
            '#0369A1',
            cols[7].w - 12,
            '600 10px Inter, system-ui, sans-serif',
            19
          );
          x += cols[7].w;

          // 9. Plan / Paquete
          const planLabel = formatFieldVisibilityPlan(row.plan_name);
          const hasPlan = formatFieldVisibilityPlan(row.plan_name, '') !== '';
          fillPill(
            ctx,
            x + 6,
            pillY,
            planLabel,
            hasPlan ? '#EEF2FF' : '#F1F5F9',
            hasPlan ? '#3730A3' : '#64748B',
            cols[8].w - 12,
            '600 10px Inter, system-ui, sans-serif',
            19
          );
          x += cols[8].w;

          // 10. Colonia · Dirección · Base
          ctx.fillStyle = '#334155';
          ctx.font = '500 11px Inter, system-ui, sans-serif';
          const loc = [
            row.colonia || 'Sin Barrio',
            row.address_detail?.trim() || '',
            row.base_code || row.base_name || '',
          ]
            .filter(Boolean)
            .join(' · ');
          const locLine = wrapTextToLines(
            loc,
            cols[9].w - 14,
            (s) => ctx.measureText(s).width,
            1
          )[0];
          ctx.fillText(locLine, x + 7, midY);

          curY += rowH;
        });

        ctx.strokeStyle = '#CBD5E1';
        ctx.strokeRect(MARGIN_X, startY, CONTENT_W, tableHeaderH + chunk.length * rowH);
      }

      drawPageFooter(ctx, pageH, pageIdx, chunks.length);
      ensurePngNotAborted(opts.signal);
      const blob = await canvasToPngBlob(canvas);
      ensurePngNotAborted(opts.signal);
      const suffix = chunks.length > 1 ? `_p${pageIdx + 1}` : '';
      out.push({ filename: `${baseFilename}${suffix}.png`, blob });
    } finally {
      releaseCanvas(canvas);
    }
    if (pageIdx + 1 < chunks.length) {
      await yieldToMainThread();
    }
  }
  return out;
}

type GroupedDrawBlock =
  | { kind: 'company'; name: string; ordersCount: number; techsCount: number; h: number }
  | { kind: 'tech'; name: string; ordersCount: number; h: number }
  | { kind: 'row'; row: FieldVisibilityOrderRow; idx: number; odd: boolean; h: number };

async function renderGroupedPages(
  logoImg: HTMLImageElement | null,
  opts: FieldVisibilityPngOptions,
  baseFilename: string
): Promise<GeneratedPngFile[]> {
  const groups = groupFieldVisibilityByCompanyAndTech(opts.orders);
  const blocks: GroupedDrawBlock[] = [];

  for (const comp of groups) {
    blocks.push({
      kind: 'company',
      name: comp.contractorName,
      ordersCount: comp.totalOrders,
      techsCount: comp.technicians.length,
      h: 30,
    });
    for (const tech of comp.technicians) {
      blocks.push({
        kind: 'tech',
        name: tech.technicianName,
        ordersCount: tech.orders.length,
        h: 25,
      });
      tech.orders.forEach((r, idx) => {
        blocks.push({
          kind: 'row',
          row: r,
          idx,
          odd: idx % 2 === 1,
          h: 28,
        });
      });
    }
  }

  const maxBodyH = MAX_PAGE_H - HEADER_H - FOOTER_H - 18;
  const pages: GroupedDrawBlock[][] = [];
  if (blocks.length === 0) {
    pages.push([]);
  } else {
    let curPage: GroupedDrawBlock[] = [];
    let curH = 0;
    for (const blk of blocks) {
      if (curPage.length > 0 && curH + blk.h > maxBodyH) {
        pages.push(curPage);
        curPage = [];
        curH = 0;
      }
      curPage.push(blk);
      curH += blk.h + (blk.kind === 'company' ? 6 : 0);
    }
    if (curPage.length > 0) pages.push(curPage);
  }

  if (pages.length > MAX_FIELD_VISIBILITY_PNG_PAGES) {
    throw new Error(
      `La vista (${opts.orders.length} OTs) generaría ${pages.length} imágenes PNG y supera el límite seguro de ${MAX_FIELD_VISIBILITY_PNG_PAGES} páginas. Filtra por empresa/técnico o descarga Excel.`
    );
  }

  const out: GeneratedPngFile[] = [];
  for (let pageIdx = 0; pageIdx < pages.length; pageIdx++) {
    ensurePngNotAborted(opts.signal);
    const pageBlocks = pages[pageIdx];
    const blocksH =
      pageBlocks.length === 0
        ? 52
        : pageBlocks.reduce((acc, b) => acc + b.h + (b.kind === 'company' ? 6 : 0), 0);
    const pageH = HEADER_H + 10 + blocksH + 8 + FOOTER_H;
    const { canvas, ctx } = createCanvasPage(pageH);
    try {
      drawPageHeader(ctx, logoImg, opts, pageIdx, pages.length);

      let curY = HEADER_H + 10;
      if (pageBlocks.length === 0) {
        ctx.fillStyle = '#64748B';
        ctx.font = '500 12px Inter, system-ui, sans-serif';
        ctx.textAlign = 'center';
        ctx.textBaseline = 'middle';
        ctx.fillText('No hay asignaciones activas bajo los filtros seleccionados.', CANVAS_W / 2, curY + 26);
        ctx.textAlign = 'left';
      } else {
        for (const blk of pageBlocks) {
          if (blk.kind === 'company') {
            curY += 4;
            ctx.fillStyle = '#0F2942';
            drawRoundRect(ctx, MARGIN_X, curY, CONTENT_W, blk.h, 6);
            ctx.fill();
            ctx.fillStyle = '#FFFFFF';
            ctx.font = '700 12.5px Inter, system-ui, sans-serif';
            ctx.textBaseline = 'middle';
            const compName = wrapTextToLines(
              blk.name,
              CONTENT_W - 210,
              (s) => ctx.measureText(s).width,
              1
            )[0];
            ctx.fillText(compName, MARGIN_X + 12, curY + blk.h / 2);
            fillRightPill(
              ctx,
              CANVAS_W - MARGIN_X - 10,
              curY + (blk.h - 19) / 2,
              `${blk.ordersCount} OT · ${blk.techsCount} Téc.`,
              '#0284C7',
              '#FFFFFF',
              170,
              '600 10.5px Inter, system-ui, sans-serif',
              19
            );
            curY += blk.h + 2;
          } else if (blk.kind === 'tech') {
            ctx.fillStyle = '#E0F2FE';
            ctx.fillRect(MARGIN_X + 8, curY, CONTENT_W - 8, blk.h);
            ctx.fillStyle = '#0284C7';
            ctx.fillRect(MARGIN_X + 8, curY, 3, blk.h);
            ctx.fillStyle = '#0C4A6E';
            ctx.font = '700 11.5px Inter, system-ui, sans-serif';
            ctx.textBaseline = 'middle';
            const techTitle = wrapTextToLines(
              `Técnico: ${blk.name}`,
              CONTENT_W - 130,
              (s) => ctx.measureText(s).width,
              1
            )[0];
            ctx.fillText(techTitle, MARGIN_X + 18, curY + blk.h / 2);
            fillRightPill(
              ctx,
              CANVAS_W - MARGIN_X - 10,
              curY + (blk.h - 18) / 2,
              `${blk.ordersCount} OT`,
              '#FFFFFF',
              '#0369A1',
              90,
              '700 10px Inter, system-ui, sans-serif',
              18
            );
            curY += blk.h;
          } else {
            const r = blk.row;
            const rowX = MARGIN_X + 8;
            const rowW = CONTENT_W - 8;
            ctx.fillStyle = blk.odd ? '#F8FAFC' : '#FFFFFF';
            ctx.fillRect(rowX, curY, rowW, blk.h);
            ctx.fillStyle = '#E2E8F0';
            ctx.fillRect(rowX, curY + blk.h - 1, rowW, 1);

            ctx.textBaseline = 'middle';
            const midY = curY + blk.h / 2;
            const pillY = curY + (blk.h - 18) / 2;
            let x = rowX + 8;

            ctx.fillStyle = '#64748B';
            ctx.font = '600 10.5px Inter, system-ui, sans-serif';
            ctx.fillText(`${blk.idx + 1}.`, x, midY);
            x += 26;

            ctx.fillStyle = '#0F2942';
            ctx.font = '600 10.5px Inter, system-ui, sans-serif';
            ctx.fillText(formatDateCell(r), x, midY);
            x += 76;

            ctx.fillStyle = '#0066CC';
            ctx.font = '700 11px Inter, system-ui, sans-serif';
            const codeLine = wrapTextToLines(
              `${r.customer_code} · ${r.sequential || '—'}`,
              120,
              (s) => ctx.measureText(s).width,
              1
            )[0];
            ctx.fillText(codeLine, x, midY);
            x += 128;

            ctx.fillStyle = '#0F172A';
            ctx.font = '600 11px Inter, system-ui, sans-serif';
            const cname = wrapTextToLines(
              r.customer_name || 'Sin Nombre',
              182,
              (s) => ctx.measureText(s).width,
              1
            )[0];
            ctx.fillText(cname, x, midY);
            x += 190;

            fillPill(
              ctx,
              x,
              pillY,
              r.order_type,
              '#E0F2FE',
              '#0369A1',
              148,
              '600 10px Inter, system-ui, sans-serif',
              18
            );
            x += 156;

            const planTxt = formatFieldVisibilityPlan(r.plan_name);
            const hasPlan = formatFieldVisibilityPlan(r.plan_name, '') !== '';
            fillPill(
              ctx,
              x,
              pillY,
              planTxt,
              hasPlan ? '#EEF2FF' : '#F1F5F9',
              hasPlan ? '#3730A3' : '#64748B',
              178,
              '600 10px Inter, system-ui, sans-serif',
              18
            );
            x += 186;

            ctx.fillStyle = '#334155';
            ctx.font = '500 11px Inter, system-ui, sans-serif';
            const loc = [
              r.colonia || 'Sin Barrio',
              r.address_detail?.trim() || '',
              r.base_code || r.base_name || '',
            ]
              .filter(Boolean)
              .join(' · ');
            const locTxt = wrapTextToLines(loc, 426, (s) => ctx.measureText(s).width, 1)[0];
            ctx.fillText(locTxt, x, midY);

            const daysBg = r.days_elapsed >= 4 ? '#FEE2E2' : r.days_elapsed >= 2 ? '#FEF3C7' : '#D1FAE5';
            const daysFg = r.days_elapsed >= 4 ? '#B91C1C' : r.days_elapsed >= 2 ? '#92400E' : '#065F46';
            fillRightPill(
              ctx,
              rowX + rowW - 8,
              pillY,
              `${r.days_elapsed}d · ${r.mct_status_name || 'Campo'}`,
              daysBg,
              daysFg,
              178,
              '600 10px Inter, system-ui, sans-serif',
              18
            );

            curY += blk.h;
          }
        }
      }

      drawPageFooter(ctx, pageH, pageIdx, pages.length);
      ensurePngNotAborted(opts.signal);
      const blob = await canvasToPngBlob(canvas);
      ensurePngNotAborted(opts.signal);
      const suffix = pages.length > 1 ? `_p${pageIdx + 1}` : '';
      out.push({ filename: `${baseFilename}${suffix}.png`, blob });
    } finally {
      releaseCanvas(canvas);
    }
    if (pageIdx + 1 < pages.length) {
      await yieldToMainThread();
    }
  }
  return out;
}

export async function generateFieldVisibilityPngFiles(
  opts: FieldVisibilityPngOptions
): Promise<GeneratedPngFile[]> {
  ensurePngNotAborted(opts.signal);
  const logoImg = await loadImageOptional(opts.logoUrl);
  ensurePngNotAborted(opts.signal);
  const dateSlug = getLocalDateSlug();
  const baseSlug = opts.filenamePrefix
    ? sanitizeSlugForFilename(opts.filenamePrefix, 'ordexa_visibilidad_campo')
    : `ordexa_visibilidad_campo_${dateSlug}`;

  if (opts.mode === 'grouped') {
    return renderGroupedPages(logoImg, opts, baseSlug);
  }
  return renderFlatPages(logoImg, opts, baseSlug);
}

export async function generatePerCompanyPngFiles(
  opts: FieldVisibilityPngOptions
): Promise<GeneratedPngFile[]> {
  ensurePngNotAborted(opts.signal);
  const logoImg = await loadImageOptional(opts.logoUrl);
  ensurePngNotAborted(opts.signal);
  const groups = groupFieldVisibilityByCompanyAndTech(opts.orders);
  const dateSlug = getLocalDateSlug();
  const out: GeneratedPngFile[] = [];

  for (const comp of groups) {
    ensurePngNotAborted(opts.signal);
    const compOrders = comp.technicians.flatMap((t) => t.orders);
    const compSlug = sanitizeSlugForFilename(comp.contractorName, 'empresa');
    const files = await renderGroupedPages(
      logoImg,
      {
        ...opts,
        mode: 'grouped',
        orders: compOrders,
        totalOrders: compOrders.length,
        totalTechnicians: comp.technicians.length,
        totalCompanies: 1,
        filtersLabel: `Empresa: ${comp.contractorName} · ${opts.filtersLabel}`,
      },
      `ordexa_campo_${compSlug}_${dateSlug}`
    );
    out.push(...files);
    if (out.length > MAX_FIELD_VISIBILITY_PNG_PAGES) {
      throw new Error(
        `El paquete por empresa supera el límite de ${MAX_FIELD_VISIBILITY_PNG_PAGES} imágenes PNG. Usa los filtros de empresa para exportar por lotes.`
      );
    }
  }

  return out;
}
