import Lenis from 'lenis';
import 'lenis/dist/lenis.css';

/**
 * Let the wheel glide. Touch screens already do this, and people can ask for less motion. Call it
 * once the page has its height. Returns a function that stops it.
 */
export function glide() {
  const calm = matchMedia('(prefers-reduced-motion: reduce)');
  let lenis: Lenis | null = null;
  const apply = () => {
    lenis?.destroy();
    lenis = calm.matches
      ? null
      : new Lenis({
          lerp: 0.12,
          autoRaf: true,
          anchors: { offset: -20 },
          // The editor and its suggestions scroll on their own.
          allowNestedScroll: true,
        });
  };
  calm.addEventListener('change', apply);
  apply();
  return () => {
    calm.removeEventListener('change', apply);
    lenis?.destroy();
  };
}
