import type { Component } from 'svelte';

export type ComponentLoader<P extends Record<string, any> = Record<string, any>> = () => Promise<{
  default: Component<P>;
}>;

export interface LazyLoadErrorInfo {
  message: string;
  detail: string;
  isVersionSkew: boolean;
  isNetworkOffline: boolean;
}

const resolvedModules = new Map<string, Component<any>>();
const inflightLoads = new Map<string, Promise<Component<any>>>();

export function classifyLazyLoadError(err: unknown): LazyLoadErrorInfo {
  const detail =
    err instanceof Error
      ? err.message
      : typeof err === 'string'
        ? err
        : 'Error desconocido al descargar el módulo.';
  const isNetworkOffline =
    typeof navigator !== 'undefined' && navigator.onLine === false;
  const isVersionSkew =
    !isNetworkOffline &&
    /Failed to fetch dynamically imported module|Importing a module script failed|ChunkLoadError|error loading dynamically imported module|Unable to preload CSS|404|MIME type/i.test(
      detail
    );

  let message = 'No se pudo cargar este módulo.';
  if (isNetworkOffline) {
    message = 'Sin conexión de red. Verifica tu conexión antes de reintentar.';
  } else if (isVersionSkew) {
    message =
      'Se detectó una versión actualizada del sistema o un recurso no disponible en el servidor.';
  }

  return { message, detail, isVersionSkew, isNetworkOffline };
}

export function getCachedLazyComponent<P extends Record<string, any>>(
  key: string
): Component<P> | null {
  return (resolvedModules.get(key) as Component<P> | undefined) ?? null;
}

export function loadLazyComponent<P extends Record<string, any>>(
  key: string,
  loader: ComponentLoader<P>,
  forceRetry = false
): Promise<Component<P>> {
  if (!forceRetry) {
    const cached = resolvedModules.get(key);
    if (cached) return Promise.resolve(cached as Component<P>);
    const inflight = inflightLoads.get(key);
    if (inflight) return inflight as Promise<Component<P>>;
  } else {
    resolvedModules.delete(key);
    inflightLoads.delete(key);
  }

  const promise = loader()
    .then((mod) => {
      if (!mod || !mod.default) {
        throw new Error(`El módulo "${key}" no exporta un componente válido.`);
      }
      resolvedModules.set(key, mod.default);
      inflightLoads.delete(key);
      return mod.default;
    })
    .catch((err) => {
      // Never cache failed chunk promises so manual retry always re-attempts download.
      inflightLoads.delete(key);
      throw err;
    });

  inflightLoads.set(key, promise);
  return promise;
}

export function resetLazyComponentCache(key?: string): void {
  if (key) {
    resolvedModules.delete(key);
    inflightLoads.delete(key);
  } else {
    resolvedModules.clear();
    inflightLoads.clear();
  }
}
