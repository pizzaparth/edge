import { useEffect, useState } from 'react';
import { fixed, whole } from '../format.ts';
import speed from '../results/speed.json';
import { Logo } from '../shared/Logo.tsx';
import lab from './lab.webp';
import { Playground } from './Playground.tsx';
import { Story } from './Story.tsx';
import { glide } from './scroll.ts';

const REPO = 'https://github.com/pizzaparth/edge';
const COMMAND = `git clone ${REPO} && cd edge && make setup lab`;

export function Landing() {
  const [copied, setCopied] = useState(false);
  useEffect(glide, []);
  const copy = () =>
    navigator.clipboard.writeText(COMMAND).then(
      () => {
        setCopied(true);
        setTimeout(() => setCopied(false), 1800);
      },
      () => {},
    );
  return (
    <>
      <header>
        <a className="brand" href="./">
          <Logo size={34} />
          Edge
        </a>
        <a href={REPO}>GitHub</a>
      </header>
      <main>
        <Story />
        <Playground />
        <section className="lab-part">
          <div>
            <h2>The whole lab fits in a tab</h2>
            <p>
              Search for strategies, test them, combine them, and keep a notebook that can repeat
              every result. The engine is written in Rust and runs on your computer. Your data never
              leaves it.
            </p>
            <a className="button main" href="lab/">
              Open the lab
            </a>
          </div>
          <div className="shot">
            <img
              src={lab}
              alt="A tested strategy in the lab"
              loading="lazy"
              width="1440"
              height="900"
            />
          </div>
          <div className="command">
            <code>{COMMAND}</code>
            <button type="button" onClick={copy}>
              {copied ? 'Copied' : 'Copy'}
            </button>
          </div>
          <p className="fact">
            On a laptop, one search of {whole(speed.search.strategies)} strategies takes{' '}
            {fixed(speed.search.seconds, 1)} seconds.
          </p>
        </section>
      </main>
      <footer>
        <p>For research only. Edge never places a trade.</p>
        <a href="https://github.com/pizzaparth">pizzaparth</a>
      </footer>
    </>
  );
}
