import { type PointerEvent, type ReactNode, useEffect, useRef, useState } from 'react';
import { fixed, whole } from '../format.ts';
import calibration from '../results/calibration.json';
import evidence from '../results/evidence.json';
import data from '../results/showcase.json';
import type { Dice } from './dice/scene.ts';
import still from './dice.webp';

const nothing = calibration.rows[0]!;
const strong = calibration.rows.at(-1)!;
const [all, , costs, twice] = data.left as [number, number, number, number];
const attempts = data.attempts as [string, number, number, number, number][];
const highest = Math.max(...attempts.map((a) => a[3]));
const wrong = Math.round(nothing.naive.share * nothing.markets);
const right = Math.round(nothing.survives.share * nothing.markets);

const calm = () => matchMedia('(prefers-reduced-motion: reduce)').matches;

const STEPS: { title: string; body: ReactNode }[] = [
  {
    title: 'Some never made money',
    body: `${whole(all - costs)} of the ${whole(all)} lose money once trading costs are paid. They fall first.`,
  },
  {
    title: 'Most could not do it twice',
    body: `Test each one on two separate periods. Only ${whole(twice)} make money in both.`,
  },
  {
    title: 'None could rule out luck',
    body: `Try ${whole(all)} ideas and some will look good by chance. Ruling that out took a Sharpe ratio of ${fixed(data.needed)}. The best had ${fixed(highest)}.`,
  },
  {
    title: 'Then we checked the checker',
    body: `We made ${whole(nothing.markets)} markets with nothing to find. Each red die is a market where a strategy was approved anyway.`,
  },
];

/** The dice, and the text that scrolls over them. Each block of text moves the dice on. */
export function Story() {
  const section = useRef<HTMLElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const dice = useRef<Dice | null>(null);
  const [failed, setFailed] = useState(false);
  const [step, setStep] = useState(0);
  const [tip, setTip] = useState<{ die: number; x: number; y: number } | null>(null);

  useEffect(() => {
    const [box, target] = [section.current!, canvas.current!];
    let live = true;
    const blocks = [...box.querySelectorAll<HTMLElement>('[data-step]')];
    const follow = () => {
      const line = innerHeight * 0.62;
      const now = blocks.findLastIndex((b) => b.getBoundingClientRect().top < line);
      setStep(Math.max(0, now));
    };
    const seen = new IntersectionObserver((entries) =>
      dice.current?.setVisible(entries.at(-1)!.isIntersecting),
    );
    const size = new ResizeObserver(() => dice.current?.resize());
    import('./dice/scene.ts')
      .then(({ Dice }) => {
        if (!live) return;
        dice.current = new Dice(target, calm());
        seen.observe(target);
        size.observe(target);
        follow();
      })
      .catch(() => live && setFailed(true));
    addEventListener('scroll', follow, { passive: true });
    return () => {
      live = false;
      removeEventListener('scroll', follow);
      seen.disconnect();
      size.disconnect();
      dice.current?.dispose();
      dice.current = null;
    };
  }, []);

  useEffect(() => {
    dice.current?.goTo(step);
    setTip(null);
    if (step < STEPS.length) {
      dice.current?.approve(0, 0);
      return;
    }
    const timer = setTimeout(
      () => dice.current?.approve(nothing.naive.share, nothing.survives.share),
      calm() ? 0 : 1300,
    );
    return () => clearTimeout(timer);
  }, [step]);

  const place = (e: PointerEvent) => {
    const box = canvas.current!.getBoundingClientRect();
    return [e.clientX - box.left, e.clientY - box.top, box.width, box.height] as const;
  };
  const move = (e: PointerEvent) => {
    if (e.pointerType !== 'mouse' || !dice.current) return;
    const [x, y, w, h] = place(e);
    dice.current.point((x / w) * 2 - 1, 1 - (y / h) * 2);
    const die =
      step < STEPS.length && !(e.target as Element).closest('a, p, h1, h2')
        ? dice.current.pick(x, y)
        : -1;
    dice.current.choose(die);
    setTip(die < 0 ? null : { die, x: Math.min(x, w - 330), y: Math.min(y, h - 130) });
  };
  const press = (e: PointerEvent) => {
    if ((e.target as Element).closest('a, button')) return;
    const [x, y] = place(e);
    dice.current?.poke(x, y);
  };

  const chosen = tip && attempts[tip.die]!;
  return (
    <section
      ref={section}
      className="story"
      onPointerMove={move}
      onPointerDown={press}
      onPointerLeave={() => {
        dice.current?.choose(-1);
        setTip(null);
      }}
    >
      <div className="track" aria-hidden="true">
        <div className="stage">
          {failed ? <img src={still} alt="" /> : <canvas ref={canvas} />}
          <div className={`names ${step === STEPS.length ? 'on' : ''}`}>
            <p>
              <b>{whole(wrong)}</b> approved by a standard test
            </p>
            <p>
              <b>{whole(right)}</b> approved by Edge
            </p>
          </div>
          {chosen && (
            <div className="formula" style={{ left: tip.x, top: tip.y }}>
              <code>{chosen[0]}</code>
              <span>
                Sharpe ratio {fixed(chosen[3])}, then {fixed(chosen[4])} on years it had never seen
              </span>
            </div>
          )}
        </div>
      </div>
      <div className="hero" data-step>
        <h1>
          Skill,
          <br />
          or luck?
        </h1>
        <p>
          Edge invents trading strategies, then does all it can to prove they were lucky. Here are{' '}
          {whole(all)} of them. Every die is one.
        </p>
        <div className="actions">
          <a className="button main" href="#playground">
            Try your own
          </a>
          <a className="button" href="lab/">
            Open the lab
          </a>
        </div>
      </div>
      {STEPS.map((s) => (
        <div className="step" key={s.title} data-step>
          <h2>{s.title}</h2>
          <p>{s.body}</p>
          {s === STEPS.at(-1) && (
            <p className="hidden">
              A standard test approved a strategy in {whole(wrong)} of them. Edge approved{' '}
              {whole(right)}.
            </p>
          )}
        </div>
      ))}
      <p className="after">
        Edge is strict, not blind. Hide a strong pattern in a market, and it finds it{' '}
        {Math.round(strong.survives.share * 100)}% of the time. On {whole(evidence.markets)} more
        markets with nothing to find, made in {evidence.families} other ways, it was fooled{' '}
        {evidence.survives === 1 ? 'once' : `${whole(evidence.survives)} times`}.
      </p>
    </section>
  );
}
