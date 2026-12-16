import type { ComponentType } from "react";
import { notifyEach } from "@/platform/listeners";

/**
 * A view in the Services tool window (IDEA's Services: Docker, HTTP requests,
 * database consoles…), one header tab each.
 */
export interface ServiceViewContribution {
  id: string;
  title: string;
  icon: string;
  /** Tab order; lower first. */
  order?: number;
  component: ComponentType;
  /** Extra Services header controls while this view is selected. */
  headerActions?: ComponentType;
  /** Listed only once shown with `showServiceView` (a request ran…), like `stripe: "onUse"`. */
  onUse?: boolean;
}

// ---------------------------------------------------------------------------
// Project endpoints supplied by framework features for request-path search.

export interface EndpointEntry {
  /** `GET`, `POST`, … */
  method: string;
  framework?: string;
  handler?: string;
  pluginId?: string;
  /** Class-level and method-level mapping joined; `{var}` kept. */
  url: string;
  controller: string;
  methodName: string;
  path: string;
  rel: string;
  line: number;
  col: number;
}

export interface EndpointProvider {
  id: string;
  endpoints(root: string): Promise<EndpointEntry[]>;
}

const endpointProviders = new Map<string, EndpointProvider>();
const endpointListeners = new Set<() => void>();
export function onEndpointsChanged(listener: () => void): () => void {
  endpointListeners.add(listener);
  return () => {
    endpointListeners.delete(listener);
  };
}
/** Endpoints a provider reports may have changed: `onEndpointsChanged` listeners ask again. */
export function endpointsChanged() {
  notifyEach(endpointListeners, (listener) => listener(), "endpoints changed");
}

export function registerEndpointProvider(p: EndpointProvider): () => void {
  endpointProviders.set(p.id, p);
  endpointsChanged();
  return () => {
    if (endpointProviders.get(p.id) === p) {
      endpointProviders.delete(p.id);
      endpointsChanged();
    }
  };
}

/** Endpoints of every provider, or of those `provider` accepts (by provider id). */
export async function searchEndpoints(
  root: string | null,
  provider: (id: string) => boolean = () => true,
): Promise<EndpointEntry[]> {
  if (!root) return [];
  const results = await Promise.allSettled(
    [...endpointProviders.values()].filter((p) => provider(p.id)).map(async (p) => p.endpoints(root)),
  );
  return results.flatMap((result) => (result.status === "fulfilled" ? result.value : []));
}
