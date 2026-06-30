import { useEffect } from 'react';
import { whole } from '../format.ts';
import { Logo } from '../shared/Logo.tsx';
import { DatasetView } from './DatasetView.tsx';
import { Notebook } from './Notebook.tsx';
import { PortfolioView } from './PortfolioView.tsx';
import { RunView } from './RunView.tsx';
import { SearchView } from './SearchView.tsx';
import { StrategyView } from './StrategyView.tsx';
import { Provider, useLab, useRoute } from './state.tsx';

const VIEWS = [
  ['data', 'Data'],
  ['strategy', 'Write'],
  ['search', 'Search'],
  ['portfolio', 'Combine'],
  ['notebook', 'Notebook'],
] as const;

export function Lab() {
  return (
    <Provider>
      <Shell />
    </Provider>
  );
}

function Shell() {
  const { data, opening, past, experiments, problem, setProblem } = useLab();
  const { attempts } = past;
  const [view, id] = useRoute();
  const title = VIEWS.find(([key]) => key === view)?.[1] ?? 'Result';
  useEffect(() => {
    document.title = `${title}: Edge lab`;
  }, [title]);
  const page =
    view === 'data' ? (
      <DatasetView />
    ) : view === 'search' ? (
      <SearchView />
    ) : view === 'portfolio' ? (
      <PortfolioView />
    ) : view === 'notebook' ? (
      <Notebook />
    ) : view === 'run' ? (
      <RunView id={id} />
    ) : (
      <StrategyView />
    );
  return (
    <div className="lab">
      <header className="side">
        <a className="brand" href="../" aria-label="Edge, home">
          <Logo size={26} />
          Edge
        </a>
        <nav aria-label="Lab">
          {VIEWS.map(([key, name]) => (
            <a
              key={key}
              href={`#/${key}`}
              aria-current={
                view === key || (view === 'run' && key === 'notebook') ? 'page' : undefined
              }
            >
              {name}
              {key === 'notebook' && experiments.length > 0 && <small>{experiments.length}</small>}
            </a>
          ))}
        </nav>
        <a className="open" href="#/data">
          <span>{data ? data.info.name : opening ? 'Opening the data' : 'No data open'}</span>
          <span>
            {attempts === 0
              ? 'No attempts yet'
              : `${whole(attempts)} attempt${attempts === 1 ? '' : 's'} so far`}
          </span>
        </a>
      </header>
      <main>
        {problem && (
          <div className="problem" role="alert">
            {problem}
            <button type="button" onClick={() => setProblem('')}>
              Dismiss
            </button>
          </div>
        )}
        {page}
      </main>
    </div>
  );
}
