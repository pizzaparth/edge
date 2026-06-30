/** Draws the dice and moves them from pose to pose. */
import {
  BackSide,
  BoxGeometry,
  Color,
  DirectionalLight,
  HemisphereLight,
  InstancedMesh,
  Matrix4,
  Mesh,
  MeshBasicMaterial,
  NeutralToneMapping,
  PCFShadowMap,
  PerspectiveCamera,
  PlaneGeometry,
  PMREMGenerator,
  Quaternion,
  Raycaster,
  Scene,
  ShadowMaterial,
  Vector2,
  Vector3,
  WebGLRenderer,
} from 'three';
import { dieGeometry, dieMaterial } from './material.ts';
import { ARRIVAL, COUNT, LIGHT, LIT, POSES, type Pose } from './poses.ts';

/** The ribbon runs through these colours, from the start of the years to the end. */
const RIPE = ['#ffa51a', '#ff6a1f', '#ff3148', '#ff2f86', '#ff74c4'].map((c) => new Color(c));
/** What the colours turn into where little light arrives. */
const DEEP = new Color('#c0004f');
const PLAIN = new Color('#e4dbe1');
const APPROVED = new Color('#ff3f5e');

const smoothTint = (t: number, out: Color) => {
  const x = Math.min(0.9999, Math.max(0, t)) * (RIPE.length - 1);
  const i = Math.floor(x);
  return out.copy(RIPE[i]!).lerp(RIPE[i + 1]!, x - i);
};

/** Each die keeps the colour of its first place on the ribbon. */
const COLOURS = Array.from({ length: COUNT }, (_, i) =>
  smoothTint(POSES[0]!.place[i * 3]! / 50 + 0.5 + Math.sin(i * 91.7) * 0.14, new Color()),
);

interface Shot {
  /** The point to look at, the distance, and the angles around it in radians. */
  look: [number, number, number];
  away: number;
  around: number;
  above: number;
  /** Moves the picture sideways and up, as a share of the screen. */
  shift: [number, number];
}

/** One camera for each pose: first for wide screens, then for tall ones. */
const SHOTS: [Shot, Shot][] = [
  [
    { look: [5, 14, 0], away: 106, around: 0.4, above: 0.1, shift: [0.165, 0.045] },
    { look: [0, 13, 0], away: 128, around: 0.32, above: 0.16, shift: [0, 0.2] },
  ],
  [
    { look: [3, 12, 0], away: 104, around: 0.12, above: 0.2, shift: [0.165, 0.045] },
    { look: [0, 10, 0], away: 128, around: 0.12, above: 0.24, shift: [0, 0.2] },
  ],
  [
    { look: [2, 10, 0], away: 104, around: -0.1, above: 0.24, shift: [0.165, 0.05] },
    { look: [0, 9, 0], away: 128, around: -0.12, above: 0.26, shift: [0, 0.2] },
  ],
  [
    { look: [0, 1, 0], away: 92, around: -0.42, above: 0.36, shift: [0.17, 0.2] },
    { look: [0, 1, 0], away: 110, around: -0.42, above: 0.42, shift: [0, 0.2] },
  ],
  [
    { look: [0, 0, 0], away: 158, around: 0, above: 1.02, shift: [0, 0.12] },
    { look: [0, 0, 0], away: 350, around: 0, above: 1.05, shift: [0, 0.12] },
  ],
];

/** The scene takes its room and its shadows from the colours of the page. */
const token = (name: string) =>
  getComputedStyle(document.documentElement).getPropertyValue(name).trim();

/** What the glossy dice reflect: a bright room with large lamps and no dark corners. */
function studio(): Scene {
  const room = new Scene();
  const box = new BoxGeometry(1, 1, 1);
  const add = (colour: string, power: number, size: number[], place: number[]) => {
    const material = new MeshBasicMaterial({
      color: new Color(colour).multiplyScalar(power),
      side: BackSide,
    });
    const mesh = new Mesh(box, material);
    mesh.scale.set(size[0]!, size[1]!, size[2]!);
    mesh.position.set(place[0]!, place[1]!, place[2]!);
    room.add(mesh);
  };
  add(token('--paper'), 0.85, [40, 24, 40], [0, 6, 0]);
  add('#ffffff', 9, [14, 0.4, 7], [-3, 16, 3]);
  add('#fff1e6', 6, [0.4, 9, 12], [-18, 6, 4]);
  add('#ffd3e4', 3, [0.4, 10, 14], [18, 5, -2]);
  add('#ffffff', 4, [10, 5, 0.4], [6, 9, 18]);
  return room;
}

const smooth = (t: number) => t * t * (3 - 2 * t);
const clamp = (t: number) => Math.min(1, Math.max(0, t));

/** Height of something dropped from `from` to `to` that bounces twice, for `t` from 0 to 1. */
function drop(from: number, to: number, t: number): number {
  const fall = from - to;
  if (t < 0.5) return to + fall * (1 - (t / 0.5) ** 2);
  const bounce = (a: number, b: number, h: number) => {
    const u = (t - a) / (b - a);
    return to + h * 4 * u * (1 - u);
  };
  if (t < 0.8) return bounce(0.5, 0.8, Math.min(3.2, 0.7 + fall * 0.09));
  return bounce(0.8, 1, Math.min(0.8, 0.2 + fall * 0.02));
}

export class Dice {
  private readonly renderer: WebGLRenderer;
  private readonly scene = new Scene();
  private readonly camera = new PerspectiveCamera(26, 1, 5, 700);
  private readonly dice: InstancedMesh;
  private readonly sun = new DirectionalLight('#fff4ea', 2.3);
  private readonly canvas: HTMLCanvasElement;
  private readonly still: boolean;
  /** Where the story is, and where the dice are. They follow at a natural speed. */
  private aim = 0;
  private at = -1;
  private approved = [0, 0];
  private lit = [0, 0];
  private pointer = new Vector2(0, 0);
  private lean = new Vector2(0, 0);
  private chosen = -1;
  private frame = 0;
  private last = 0;
  private visible = true;
  /** When each die was last flicked, how high, and around which axis. */
  private readonly flick = new Float32Array(COUNT).fill(-99);
  private readonly power = new Float32Array(COUNT);
  private readonly delay = new Float32Array(COUNT);
  private readonly axis = new Float32Array(COUNT * 3);
  private readonly matrix = new Matrix4();
  private readonly place = new Vector3();
  private readonly turn = new Quaternion();
  private readonly other = new Quaternion();
  private readonly scale = new Vector3();

  constructor(canvas: HTMLCanvasElement, still: boolean) {
    this.canvas = canvas;
    this.still = still;
    const small = Math.min(screen.width, screen.height) < 700;
    this.renderer = new WebGLRenderer({
      canvas,
      antialias: true,
      alpha: true,
      failIfMajorPerformanceCaveat: true,
    });
    // Without a graphics card, a picture is better than a slow page. Browsers do not always admit
    // that they draw in software, so ask for the name of the renderer too.
    const gl = this.renderer.getContext();
    const names = gl.getExtension('WEBGL_debug_renderer_info');
    const name = String(gl.getParameter(names ? names.UNMASKED_RENDERER_WEBGL : gl.RENDERER));
    if (/swiftshader|llvmpipe|software|basic render/i.test(name)) {
      this.renderer.dispose();
      throw new Error('There is no graphics card.');
    }
    this.renderer.toneMapping = NeutralToneMapping;
    this.renderer.toneMappingExposure = 1.0;
    this.renderer.shadowMap.enabled = true;
    this.renderer.shadowMap.type = PCFShadowMap;
    this.renderer.setPixelRatio(Math.min(small ? 1.75 : 2, window.devicePixelRatio || 1));

    const room = new PMREMGenerator(this.renderer);
    this.scene.environment = room.fromScene(studio(), 0.02).texture;
    this.scene.environmentIntensity = 0.62;
    room.dispose();
    this.sun.position.set(-30, 78, 30);
    this.sun.castShadow = true;
    const size = small ? 1024 : 2048;
    this.sun.shadow.mapSize.set(size, size);
    this.sun.shadow.radius = 9;
    this.sun.shadow.normalBias = 0.03;
    this.scene.add(this.sun, this.sun.target, new HemisphereLight('#ffffff', '#ff9fc0', 1.15));

    const ground = new Mesh(
      new PlaneGeometry(900, 900),
      new ShadowMaterial({ color: token('--shade'), opacity: 0.13 }),
    );
    ground.rotation.x = -Math.PI / 2;
    ground.receiveShadow = true;
    this.scene.add(ground);

    this.dice = new InstancedMesh(dieGeometry(small ? 2 : 3), dieMaterial(), COUNT);
    this.dice.castShadow = true;
    this.dice.receiveShadow = true;
    this.dice.frustumCulled = false;
    this.scene.add(this.dice);

    for (let i = 0; i < COUNT; i++) {
      const [a, b, c] = [Math.sin(i * 12.99), Math.sin(i * 78.23), Math.sin(i * 37.72)];
      const n = Math.hypot(a, b, c) || 1;
      this.axis.set([a / n, b / n, c / n], i * 3);
      this.delay[i] = Math.abs(Math.sin(i * 43.17));
      this.dice.setColorAt(i, COLOURS[i]!);
    }
    if (still) this.at = 0;
    this.resize();
    this.wake();
  }

  resize() {
    const { clientWidth: w, clientHeight: h } = this.canvas;
    if (!w || !h) return;
    this.renderer.setSize(w, h, false);
    this.camera.aspect = w / h;
    this.wake();
  }

  /** Go to a point of the story. Whole numbers are poses. */
  goTo(position: number) {
    this.aim = Math.min(POSES.length - 1, Math.max(0, position));
    this.wake();
  }

  /** Light a share of each carpet. */
  approve(left: number, right: number) {
    this.approved = [left * (COUNT / 2), right * (COUNT / 2)];
    this.wake();
  }

  point(x: number, y: number) {
    this.pointer.set(x, y);
    this.wake();
  }

  setVisible(visible: boolean) {
    this.visible = visible;
    if (visible) this.wake();
  }

  wake() {
    if (!this.frame && this.visible) this.frame = requestAnimationFrame(this.tick);
  }

  private readonly tick = (now: number) => {
    this.frame = 0;
    const passed = this.last ? Math.min(0.05, (now - this.last) / 1000) : 0.016;
    const time = now / 1000;
    if (this.last) this.adapt(now - this.last);
    if (this.still) this.at = this.aim;
    else {
      // Falling takes the time that falling takes, however fast the page is scrolled.
      const speed = this.at < 0 ? 0.46 : 0.62 + Math.max(0, Math.abs(this.aim - this.at) - 1) * 1.6;
      const gap = this.aim - this.at;
      this.at += Math.sign(gap) * Math.min(Math.abs(gap), speed * passed);
    }
    const ease = this.still ? 1 : 1 - Math.exp(-passed * 5);
    this.lean.lerp(this.pointer, ease);
    let moving = Math.abs(this.aim - this.at) > 1e-4 || this.lean.distanceTo(this.pointer) > 0.002;
    for (const side of [0, 1]) {
      const gap = this.approved[side]! - this.lit[side]!;
      this.lit[side] =
        Math.abs(gap) < 0.5 ? this.approved[side]! : this.lit[side]! + gap * ease * 0.7;
      if (gap) moving = true;
    }
    if (this.move(time)) moving = true;
    this.aimCamera();
    this.renderer.render(this.scene, this.camera);
    this.last = moving ? now : 0;
    if (moving) this.wake();
  };

  private slow = 0;
  private level = 0;
  /** Give up detail, one step at a time, when frames take too long. */
  private adapt(took: number) {
    this.slow = took > 34 ? this.slow + 1 : Math.max(0, this.slow - 0.5);
    if (this.slow < 14 || this.level > 2) return;
    this.slow = 0;
    this.level++;
    if (this.level === 1) {
      this.renderer.setPixelRatio(1);
      this.resize();
    } else if (this.level === 2) this.sun.castShadow = false;
  }

  /** Put every die in its place. Returns whether any flicked die is still in the air. */
  private move(time: number): boolean {
    const at = Math.max(-1, this.at);
    const index = Math.min(POSES.length - 2, Math.floor(at));
    const t = at - index;
    const a: Pose = index < 0 ? ARRIVAL : POSES[index]!;
    const b = POSES[index + 1]!;
    const arriving = index < 0;
    const toCarpet = index + 1 === POSES.length - 1;
    const colours = toCarpet ? smooth(clamp((t - 0.35) / 0.5)) : 0;
    let flying = false;
    const colour = new Color();
    for (let i = 0; i < COUNT; i++) {
      const k = i * 3;
      const q = i * 4;
      const falls = b.fell[i]! && !a.fell[i]!;
      const x0 = a.place[k]!;
      const y0 = a.place[k + 1]!;
      // Dice leave one after another: from the left on arrival, and from the top when they fall.
      const order = arriving
        ? (1 - clamp(b.place[k]! / 50 + 0.5)) * 0.7 + this.delay[i]! * 0.3
        : falls
          ? this.delay[i]! * 0.6 + (1 - clamp(y0 / 28)) * 0.4
          : this.delay[i]!;
      const wait = arriving ? 0.55 : falls ? 0.38 : 0.45;
      const u = clamp((t - order * wait) / (1 - wait));
      const s = smooth(u);
      let turns = 0;
      if (arriving) {
        // Thrown hard, and slower and slower until time stops.
        const out = 1 - (1 - u) ** 3;
        this.place.set(
          x0 + (b.place[k]! - x0) * out,
          y0 + (b.place[k + 1]! - y0) * out + Math.sin(out * Math.PI) * 3,
          a.place[k + 2]! + (b.place[k + 2]! - a.place[k + 2]!) * out,
        );
        turns = (1 - out) * 2.2;
      } else if (falls) {
        const slide = 1 - (1 - u) ** 2.2;
        this.place.set(
          x0 + (b.place[k]! - x0) * slide,
          drop(y0, b.place[k + 1]!, u) + (u < 0.25 ? Math.sin((u / 0.25) * Math.PI) * 0.9 : 0),
          a.place[k + 2]! + (b.place[k + 2]! - a.place[k + 2]!) * slide,
        );
        turns = (1 - u) ** 1.6 * u * 9;
      } else {
        const far = Math.hypot(b.place[k]! - x0, b.place[k + 2]! - a.place[k + 2]!);
        const lift = toCarpet ? 5 + this.delay[i]! * 7 : Math.min(2.5, far * 0.22);
        this.place.set(
          x0 + (b.place[k]! - x0) * s,
          y0 + (b.place[k + 1]! - y0) * s + Math.sin(u * Math.PI) * lift,
          a.place[k + 2]! + (b.place[k + 2]! - a.place[k + 2]!) * s,
        );
        turns = toCarpet ? Math.sin(u * Math.PI) * 0.5 : 0;
      }
      this.turn.fromArray(a.turn, q);
      this.other.fromArray(b.turn, q);
      this.turn.slerp(this.other, s);

      // Dice in the air drift a little, as if time ran a thousand times slower.
      const air =
        this.still || this.level > 2
          ? 0
          : (b.fell[i] || toCarpet ? 0 : s) + (a.fell[i] || arriving ? 0 : 1 - s);
      if (air) {
        const phase = this.delay[i]! * 40;
        this.place.y += Math.sin(time * 0.5 + phase) * 0.3 * air;
        turns += Math.sin(time * 0.32 + phase * 1.7) * 0.09 * air;
        flying = true;
      }

      let tall = 1;
      if (colours > 0) {
        const side = i < COUNT / 2 ? 0 : 1;
        const on = clamp(this.lit[side]! - LIT[i % (COUNT / 2)]!) * colours;
        colour.copy(COLOURS[i]!).lerp(PLAIN, colours).lerp(APPROVED, on);
        this.place.y += on * 1.4;
        tall = 1 + on * 0.18;
      }

      const dark = (b.fell[i] || toCarpet ? 0 : s) + (a.fell[i] ? 0 : 1 - s);
      if (colours <= 0) colour.copy(COLOURS[i]!);
      if (dark > 0) colour.lerp(DEEP, (1 - LIGHT[i]!) * 0.55 * Math.min(1, dark));
      this.dice.setColorAt(i, colour);

      const since = time - this.flick[i]!;
      if (since < 0.9 + this.power[i]! * 0.09) {
        flying = true;
        if (since > 0) {
          const v = since / (0.6 + this.power[i]! * 0.09);
          if (v < 1) {
            this.place.y += this.power[i]! * 4 * v * (1 - v);
            turns += v < 1 ? smooth(v) * 2 : 0;
          }
        }
      }
      if (turns) {
        const half = turns * Math.PI;
        const w = Math.sin(half);
        this.other.set(
          this.axis[k]! * w,
          this.axis[k + 1]! * w,
          this.axis[k + 2]! * w,
          Math.cos(half),
        );
        this.turn.premultiply(this.other);
      }
      const size = i === this.chosen ? 1.35 : tall;
      this.matrix.compose(this.place, this.turn, this.scale.set(size, size, size));
      this.dice.setMatrixAt(i, this.matrix);
    }
    this.dice.instanceColor!.needsUpdate = true;
    this.dice.instanceMatrix.needsUpdate = true;
    return flying;
  }

  private aimCamera() {
    const { camera } = this;
    const tall = camera.aspect < 0.95 ? 1 : 0;
    const at = Math.max(0, this.at);
    const i = Math.min(SHOTS.length - 2, Math.floor(at));
    const t = smooth(at - i);
    const [a, b] = [SHOTS[i]![tall]!, SHOTS[i + 1]![tall]!];
    const mix = (x: number, y: number) => x + (y - x) * t;
    // Screens that are not very wide need more distance to fit the same picture.
    const fit = tall ? 1 : Math.max(1, 1.62 / camera.aspect);
    const away = mix(a.away, b.away) * fit;
    const around = mix(a.around, b.around) + this.lean.x * 0.07;
    const above = mix(a.above, b.above) - this.lean.y * 0.035;
    const look = a.look.map((v, k) => mix(v, b.look[k]!)) as [number, number, number];
    camera.position.set(
      look[0] + Math.sin(around) * Math.cos(above) * away,
      look[1] + Math.sin(above) * away,
      look[2] + Math.cos(around) * Math.cos(above) * away,
    );
    camera.lookAt(...look);
    const { clientWidth: w, clientHeight: h } = this.canvas;
    const [sx, sy] = [mix(a.shift[0], b.shift[0]), mix(a.shift[1], b.shift[1])];
    camera.setViewOffset(w, h, -sx * w, -sy * h, w, h);
    camera.updateProjectionMatrix();

    const reach = mix(i < 3 ? 46 : 46, i + 1 < 4 ? 46 : 72);
    const box = this.sun.shadow.camera;
    if (Math.abs(box.right - reach) > 0.01) {
      box.left = box.bottom = -reach;
      box.right = box.top = reach;
      box.near = 1;
      box.far = 240;
      box.updateProjectionMatrix();
    }
  }

  private readonly ray = new Raycaster();
  private aimRay(x: number, y: number) {
    const { clientWidth: w, clientHeight: h } = this.canvas;
    this.ray.setFromCamera(new Vector2((x / w) * 2 - 1, 1 - (y / h) * 2), this.camera);
  }

  /** The die under a point of the canvas, or -1. */
  pick(x: number, y: number): number {
    this.aimRay(x, y);
    const { origin, direction } = this.ray.ray;
    let best = -1;
    let nearest = Number.POSITIVE_INFINITY;
    for (let i = 0; i < COUNT; i++) {
      this.dice.getMatrixAt(i, this.matrix);
      this.place.setFromMatrixPosition(this.matrix).sub(origin);
      const along = this.place.dot(direction);
      if (along < 0 || along > nearest) continue;
      if (this.place.lengthSq() - along * along < 0.42) {
        nearest = along;
        best = i;
      }
    }
    return best;
  }

  choose(die: number) {
    if (die === this.chosen) return;
    this.chosen = die;
    this.wake();
  }

  /** Make the dice near a point jump. Returns whether there were any. */
  poke(x: number, y: number, reach = 7): boolean {
    const die = this.pick(x, y);
    if (die < 0 || this.still) return false;
    this.dice.getMatrixAt(die, this.matrix);
    const middle = new Vector3().setFromMatrixPosition(this.matrix);
    this.shake(middle, reach, 6);
    return true;
  }

  /** Throw everything on the floor up in the air again. */
  roll() {
    if (!this.still) this.shake(new Vector3(0, 0, 0), 60, 13);
  }

  private shake(middle: Vector3, reach: number, height: number) {
    const now = performance.now() / 1000;
    for (let i = 0; i < COUNT; i++) {
      this.dice.getMatrixAt(i, this.matrix);
      const far = this.place.setFromMatrixPosition(this.matrix).distanceTo(middle);
      if (far > reach) continue;
      this.flick[i] = now + far * 0.018;
      this.power[i] = height * (1 - far / reach) ** 0.6 * (0.6 + this.delay[i]! * 0.8);
    }
    this.wake();
  }

  dispose() {
    cancelAnimationFrame(this.frame);
    this.visible = false;
    this.renderer.dispose();
    this.renderer.forceContextLoss();
  }
}
