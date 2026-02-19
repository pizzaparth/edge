/** A small event queue. Events run in order of day, then phase, then arrival. */

export type Phase = 'actions' | 'open' | 'close' | 'fill' | 'risk' | 'signal';
const ORDER: Record<Phase, number> = { actions: 0, open: 1, close: 2, fill: 3, risk: 4, signal: 5 };

export interface Event {
  day: number;
  phase: Phase;
}

export class EventQueue {
  private heap: { event: Event; key: number; order: number }[] = [];
  private count = 0;

  get size(): number {
    return this.heap.length;
  }

  push(event: Event) {
    const item = { event, key: event.day * 8 + ORDER[event.phase], order: this.count++ };
    const h = this.heap;
    let i = h.length;
    h.push(item);
    while (i > 0) {
      const parent = (i - 1) >> 1;
      if (!before(item, h[parent]!)) break;
      h[i] = h[parent]!;
      i = parent;
    }
    h[i] = item;
  }

  pop(): Event | undefined {
    const h = this.heap;
    const top = h[0];
    const item = h.pop();
    if (!top || !item) return undefined;
    if (h.length) {
      let i = 0;
      for (;;) {
        let child = 2 * i + 1;
        if (child >= h.length) break;
        if (child + 1 < h.length && before(h[child + 1]!, h[child]!)) child++;
        if (!before(h[child]!, item)) break;
        h[i] = h[child]!;
        i = child;
      }
      h[i] = item;
    }
    return top.event;
  }
}

const before = (a: { key: number; order: number }, b: { key: number; order: number }) =>
  a.key < b.key || (a.key === b.key && a.order < b.order);
