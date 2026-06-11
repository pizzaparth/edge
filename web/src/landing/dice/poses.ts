/**
 * Where every die is at each point of the story.
 *
 * There are 2,000 dice, one for each strategy that was tried. A pose holds the position and the
 * rotation of all of them. The scene moves the dice from one pose to the next.
 */
import data from '../../results/showcase.json';

export type Attempt = [
  signal: string,
  family: number,
  passed: number,
  before: number,
  after: number,
];
export const attempts = data.attempts as Attempt[];
export const COUNT = attempts.length;

export interface Pose {
  /** Three numbers for each die. */
  place: Float32Array;
  /** Four numbers for each die: a unit quaternion. */
  turn: Float32Array;
  /** 1 for dice that tumbled onto the floor on the way to this pose. */
  fell: Uint8Array;
}

/** The same numbers on every visit. */
function numbers(seed: number) {
  let s = seed;
  return () => {
    s = (s + 0x6d2b79f5) | 0;
    let t = Math.imul(s ^ (s >>> 15), 1 | s);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const HALF = Math.SQRT1_2;
/** Rotations that bring each face to the top. */
const FACES: [number, number, number, number][] = [
  [0, 0, 0, 1],
  [HALF, 0, 0, HALF],
  [-HALF, 0, 0, HALF],
  [0, 0, HALF, HALF],
  [0, 0, -HALF, HALF],
  [1, 0, 0, 0],
];

type Quaternion = [number, number, number, number];
export function multiply(a: Quaternion, b: Quaternion): Quaternion {
  return [
    a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
    a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
    a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
    a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
  ];
}

/** The real growth of the best strategy, on a logarithmic scale from 0 to 1, made smooth. */
const growth = (() => {
  const g = data.best.growth.map(Math.log);
  const [lo, hi] = [Math.min(...g), Math.max(...g)];
  const soft = g.map((_, i) => {
    let sum = 0;
    let weight = 0;
    for (let k = -4; k <= 4; k++) {
      const w = Math.exp(-(k * k) / 5);
      sum += w * g[Math.min(g.length - 1, Math.max(0, i + k))]!;
      weight += w;
    }
    return (sum / weight - lo) / (hi - lo);
  });
  return (t: number) => {
    const x = Math.min(0.9999, Math.max(0, t)) * (soft.length - 1);
    const i = Math.floor(x);
    const u = x - i;
    const at = (k: number) => soft[Math.min(soft.length - 1, Math.max(0, k))]!;
    const [a, b, c, d] = [at(i - 1), at(i), at(i + 1), at(i + 2)];
    return b + 0.5 * u * (c - a + u * (2 * a - 5 * b + 4 * c - d + u * (3 * (b - c) + d - a)));
  };
})();

type Point = [number, number, number];

/** Where the ribbon runs: up along the growth curve, and gently toward and away from the eye. */
function path(t: number): Point {
  return [
    -23 + 46 * t,
    3.2 + 25 * growth(t) ** 1.25,
    7.5 * Math.sin(t * 5.2 + 0.4) * (1 - t * 0.35),
  ];
}
/** Radius of the stream of dice. It opens up as the money grows. */
const girth = (t: number) => 1.5 + 6.2 * t ** 1.35;

/** Equal numbers of dice need unequal lengths, because the stream gets wider. */
const along = (() => {
  const n = 600;
  const sums = [0];
  for (let i = 0; i < n; i++) {
    const [a, b] = [path(i / n), path((i + 1) / n)];
    const long = Math.hypot(b[0] - a[0], b[1] - a[1], b[2] - a[2]);
    sums.push(sums[i]! + long * girth((i + 0.5) / n) ** 1.7);
  }
  return (share: number) => {
    const wanted = share * sums[n]!;
    let lo = 0;
    let hi = n;
    while (hi - lo > 1) {
      const mid = (lo + hi) >> 1;
      if (sums[mid]! < wanted) lo = mid;
      else hi = mid;
    }
    return (lo + (wanted - sums[lo]!) / (sums[hi]! - sums[lo]! || 1)) / n;
  };
})();

/** One throw of all the dice, stopped in the air. Dice are pushed apart until none overlap. */
const thrown = (() => {
  const random = numbers(17);
  const middle = new Float32Array(COUNT * 3);
  const place = new Float32Array(COUNT * 3);
  const turn = new Float32Array(COUNT * 4);
  for (let i = 0; i < COUNT; i++) {
    const t = along((i * 0.618034) % 1);
    const p = path(t);
    middle.set(p, i * 3);
    // A few dice fly wide of the rest.
    const wide = girth(t) * (random() < 0.07 ? 1.25 + random() * 0.6 : 1);
    const angle = random() * Math.PI * 2;
    const up = random() * 2 - 1;
    const r = wide * random() ** 0.42;
    const flat = Math.sqrt(1 - up * up);
    place[i * 3] = p[0] + Math.cos(angle) * flat * r * 0.9;
    place[i * 3 + 1] = Math.max(1.2, p[1] + up * r);
    place[i * 3 + 2] = p[2] + Math.sin(angle) * flat * r;
    const q = [random() - 0.5, random() - 0.5, random() - 0.5, random() - 0.5];
    const n = Math.hypot(...q) || 1;
    turn.set(
      q.map((v) => v / n),
      i * 4,
    );
  }
  const apart = 1.5;
  for (let round = 0; round < 14; round++) {
    const cells = new Map<number, number[]>();
    const cell = (x: number, y: number, z: number) => (x + 90) * 40000 + (y + 90) * 200 + z + 90;
    const at = (i: number) => Math.floor(place[i]! / apart);
    for (let i = 0; i < COUNT; i++) {
      const key = cell(at(i * 3), at(i * 3 + 1), at(i * 3 + 2));
      const list = cells.get(key);
      if (list) list.push(i);
      else cells.set(key, [i]);
    }
    for (let i = 0; i < COUNT; i++) {
      const [x, y, z] = [at(i * 3), at(i * 3 + 1), at(i * 3 + 2)];
      for (let c = 0; c < 27; c++) {
        const near = cells.get(
          cell(x + (c % 3) - 1, y + (Math.floor(c / 3) % 3) - 1, z + Math.floor(c / 9) - 1),
        );
        for (const j of near ?? []) {
          if (j <= i) continue;
          const d = [0, 1, 2].map((k) => place[j * 3 + k]! - place[i * 3 + k]!) as Point;
          const far = Math.hypot(...d) || 0.01;
          if (far >= apart) continue;
          const push = ((apart - far) / far) * 0.5;
          for (let k = 0; k < 3; k++) {
            place[i * 3 + k]! -= d[k]! * push;
            place[j * 3 + k]! += d[k]! * push;
          }
        }
      }
    }
  }
  return { middle, place, turn };
})();

/** The throw with only some of the dice left. They draw closer to the middle of the stream. */
function stream(alive: number[], out: Pose) {
  const slim = (alive.length / COUNT) ** 0.4;
  for (const die of alive) {
    for (let k = die * 3; k < die * 3 + 3; k++) {
      out.place[k] = thrown.middle[k]! + (thrown.place[k]! - thrown.middle[k]!) * slim;
    }
    out.turn.set(thrown.turn.subarray(die * 4, die * 4 + 4), die * 4);
  }
}

/** A place on the floor for every die, as if they had tumbled there. */
const floor = (() => {
  const random = numbers(29);
  const place = new Float32Array(COUNT * 3);
  const turn = new Float32Array(COUNT * 4);
  const layers = [
    { n: 1180, y: 0.5, wide: 33, deep: 19, gap: 1.36 },
    { n: 560, y: 1.38, wide: 20, deep: 11.5, gap: 1.26 },
    { n: COUNT - 1740, y: 2.22, wide: 12, deep: 7, gap: 1.2 },
  ];
  const spots: { x: number; y: number; z: number; tilt: number }[] = [];
  for (const [index, l] of layers.entries()) {
    const cells: { x: number; z: number; far: number }[] = [];
    for (let x = -l.wide * 1.6; x <= l.wide * 1.6; x += l.gap) {
      for (let z = -l.deep * 1.6; z <= l.deep * 1.6; z += l.gap) {
        const far = Math.hypot(x / l.wide, z / l.deep) + (random() - 0.5) * 0.62;
        cells.push({ x, z, far });
      }
    }
    cells.sort((a, b) => a.far - b.far);
    for (const c of cells.slice(0, l.n)) {
      const loose = (l.gap - 1) * 0.6;
      spots.push({
        x: c.x + (random() - 0.5) * loose,
        y: l.y + (index ? (random() - 0.5) * 0.3 : 0),
        z: c.z + (random() - 0.5) * loose,
        tilt: index ? 0.55 : 0,
      });
    }
  }
  for (let i = spots.length - 1; i > 0; i--) {
    const j = Math.floor(random() * (i + 1));
    [spots[i], spots[j]] = [spots[j]!, spots[i]!];
  }
  for (let i = 0; i < COUNT; i++) {
    const s = spots[i]!;
    place.set([s.x, s.y, s.z], i * 3);
    const yaw = random() * Math.PI;
    const lean = (random() - 0.5) * 2 * s.tilt;
    const face = FACES[Math.floor(random() * 6)]!;
    const flat = multiply([0, Math.sin(yaw), 0, Math.cos(yaw)], face);
    turn.set(multiply([Math.sin(lean / 2), 0, 0, Math.cos(lean / 2)], flat), i * 4);
  }
  return { place, turn };
})();

const empty = (): Pose => ({
  place: new Float32Array(COUNT * 3),
  turn: new Float32Array(COUNT * 4),
  fell: new Uint8Array(COUNT),
});

/** The throw after some gates. Dice that failed one of them lie on the floor. */
function after(gates: number): Pose {
  const pose = empty();
  const alive: number[] = [];
  for (let i = 0; i < COUNT; i++) {
    if (attempts[i]![2] >= gates) alive.push(i);
    else {
      pose.place.set(floor.place.subarray(i * 3, i * 3 + 3), i * 3);
      pose.turn.set(floor.turn.subarray(i * 4, i * 4 + 4), i * 4);
      pose.fell[i] = 1;
    }
  }
  stream(alive, pose);
  return pose;
}

/** Two carpets of 1,000 dice. `approved` dice in each one stand up from the others. */
export const CARPET = { across: 40, down: 25, gap: 1.3, apart: 7 };
function carpets(): Pose {
  const pose = empty();
  const { across, down, gap, apart } = CARPET;
  for (let i = 0; i < COUNT; i++) {
    const right = i >= COUNT / 2;
    const k = i % (COUNT / 2);
    const x = ((k % across) - (across - 1) / 2) * gap;
    const z = (Math.floor(k / across) - (down - 1) / 2) * gap;
    const middle = (((across - 1) * gap + apart) / 2) * (right ? 1 : -1);
    pose.place.set([x + middle, 0.5, z], i * 3);
    pose.turn.set(FACES[0]!, i * 4);
  }
  return pose;
}

/** All poses in the order of the story. */
export const POSES: Pose[] = [after(0), after(2), after(3), after(4), carpets()];

/** Before the throw: all dice are in a hand below the left edge of the screen. */
export const ARRIVAL: Pose = (() => {
  const pose = empty();
  const random = numbers(5);
  for (let i = 0; i < COUNT; i++) {
    pose.place.set([-62 - random() * 9, -9 + random() * 7, 16 + random() * 9], i * 3);
    pose.turn.set(FACES[Math.floor(random() * 6)]!, i * 4);
  }
  return pose;
})();

/** How much light each die gets in the first pose: less in the middle of the crowd. */
export const LIGHT = (() => {
  const { place } = thrown;
  const light = new Float32Array(COUNT);
  for (let i = 0; i < COUNT; i++) {
    let above = 0;
    for (let j = 0; j < COUNT; j++) {
      const [x, y, z] = [0, 1, 2].map((k) => place[j * 3 + k]! - place[i * 3 + k]!) as Point;
      // Dice toward the sun count more.
      const far = Math.hypot(x, y, z);
      if (far > 0 && far < 5.5)
        above += (1 + (y * 0.86 - x * 0.34 + z * 0.34) / far) * (1 - far / 5.5);
    }
    light[i] = 1 / (1 + (above / 17) ** 2);
  }
  return light;
})();

/** Which carpet dice are lit, in a fixed shuffled order. `rank` is the place in that order. */
export const LIT = (() => {
  const random = numbers(3);
  const order = Array.from({ length: COUNT / 2 }, (_, i) => i);
  for (let i = order.length - 1; i > 0; i--) {
    const j = Math.floor(random() * (i + 1));
    [order[i], order[j]] = [order[j]!, order[i]!];
  }
  const rank = new Uint16Array(COUNT / 2);
  order.forEach((die, place) => {
    rank[die] = place;
  });
  return rank;
})();
