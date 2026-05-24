import { useEffect, useState } from 'react';
import { engine } from '../engine/client.ts';
import type { Compiled, Diagnostic } from '../engine/types.ts';

/** Compile while the person types. Returns the newest answer, and whether it is up to date. */
export function useCompiler(source: string, key: string | null, on = true) {
  const [state, set] = useState<{
    source: string;
    diagnostics: Diagnostic[];
    program: Compiled | null;
  }>({ source: '', diagnostics: [], program: null });
  useEffect(() => {
    if (!on) return;
    let current = true;
    const timer = setTimeout(() => {
      engine
        .compile(source, key)
        .then((r) => current && set({ source, ...r }))
        .catch(() => {});
    }, 120);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [source, key, on]);
  const fresh = state.source === source;
  return { ...state, fresh, diagnostics: fresh ? state.diagnostics : [] };
}
