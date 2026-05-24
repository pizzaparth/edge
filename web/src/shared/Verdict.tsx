import type { Check, Outcome, Status, Verdict as Word } from '../engine/types.ts';
import { Seal } from './Seal.tsx';

export const VERDICT: Record<Word, string> = {
  survives: 'Survives',
  inconclusive: 'Inconclusive',
  rejected: 'Rejected',
};
const STATUS: Record<Status, string> = {
  pass: 'Pass',
  warn: 'Doubt',
  fail: 'Fail',
  skip: 'Not run',
};

export function Verdict({ result, hash }: { result: Outcome; hash: string }) {
  return (
    <div className={`verdict ${result.verdict}`} role="status">
      <Seal hash={hash} />
      <div>
        <h3>{VERDICT[result.verdict]}</h3>
        <p>{result.summary}</p>
      </div>
    </div>
  );
}

/** A shape as well as a colour, so that the result does not depend on seeing colour. */
export function Mark({ status }: { status: Status }) {
  const path = {
    pass: 'M3 8.5l3.2 3.2L13 4.8',
    fail: 'M4 4l8 8M12 4l-8 8',
    warn: 'M8 3v6M8 12.2v.1',
    skip: 'M4 8h8',
  }[status];
  return (
    <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
      <path d={path} fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" />
    </svg>
  );
}

export function Checks({ checks, brief = false }: { checks: Check[]; brief?: boolean }) {
  const shown = brief ? checks.filter((c) => c.status !== 'skip') : checks;
  return (
    <ul className="checks">
      {shown.map((c) => (
        <li key={c.id} className={c.status}>
          <span className="status">
            <Mark status={c.status} />
            {STATUS[c.status]}
          </span>
          <div>
            <h4>
              {c.title}
              {!c.core && !brief && <small> supporting</small>}
            </h4>
            <p>{c.finding}</p>
          </div>
        </li>
      ))}
    </ul>
  );
}
