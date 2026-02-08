/** Compile source code into a program that can run on a dataset. */
import { FIELD_UNITS, type Panel, selectAssets, type Unit } from '../data/panel.ts';
import {
  type Diagnostic,
  locate,
  type PortfolioSpec,
  type StrategyAst,
  SyntaxProblem,
} from './ast.ts';
import { Checker } from './check.ts';
import { interpret, type ResultCache } from './interpret.ts';
import { type Node, warmup } from './ir.ts';
import { parse } from './parser.ts';
import { type CompiledStats, compileWasm } from './wasm.ts';

export interface Program {
  source: string;
  ast: StrategyAst;
  portfolio: PortfolioSpec;
  nodes: Node[];
  output: number;
  /** Days of history needed before the first signal. */
  warmup: number;
  /** Operations written, and operations left after optimisation. */
  operations: { before: number; after: number };
}

export interface CompileResult {
  program: Program | null;
  diagnostics: Diagnostic[];
}

export function compile(source: string, fields: Record<string, Unit> = FIELD_UNITS): CompileResult {
  const report = (p: SyntaxProblem, severity: Diagnostic['severity']): Diagnostic => ({
    severity,
    message: p.message,
    ...p.span,
    ...locate(source, p.span.start),
    ...(p.hint && { hint: p.hint }),
  });
  let ast: StrategyAst;
  try {
    ast = parse(source);
  } catch (e) {
    if (!(e instanceof SyntaxProblem)) throw e;
    return { program: null, diagnostics: [report(e, 'error')] };
  }
  return build(source, ast, fields, report);
}

/** Compile a tree directly. The search builds trees, not text. */
export function compileAst(
  ast: StrategyAst,
  fields: Record<string, Unit> = FIELD_UNITS,
): Program | null {
  return build('', ast, fields, (p, severity) => ({
    severity,
    message: p.message,
    ...p.span,
    line: 1,
    column: 1,
  })).program;
}

function build(
  source: string,
  ast: StrategyAst,
  fields: Record<string, Unit>,
  report: (p: SyntaxProblem, severity: Diagnostic['severity']) => Diagnostic,
): CompileResult {
  const checker = new Checker(fields);
  const root = checker.strategy(ast);
  const diagnostics = checker.issues
    .map((i) => report(i.problem, i.severity))
    .sort((a, b) => a.start - b.start);
  if (root === null || diagnostics.some((d) => d.severity === 'error')) {
    return { program: null, diagnostics };
  }
  const { nodes, output } = checker.graph.prune(root);
  const work = nodes.filter((n) => n.op !== 'const' && n.op !== 'field').length;
  return {
    diagnostics,
    program: {
      source,
      ast,
      portfolio: ast.portfolio,
      nodes,
      output,
      warmup: warmup(nodes)[output]!,
      operations: { before: checker.graph.requested, after: work },
    },
  };
}

export class StrategyError extends Error {
  readonly diagnostics: Diagnostic[];
  constructor(diagnostics: Diagnostic[]) {
    const d = diagnostics.find((x) => x.severity === 'error')!;
    super(`Line ${d.line}: ${d.message}${d.hint ? ` ${d.hint}` : ''}`);
    this.diagnostics = diagnostics;
  }
}

/** Compile, or throw with the first error. */
export function compileOrThrow(source: string, fields?: Record<string, Unit>): Program {
  const { program, diagnostics } = compile(source, fields);
  if (!program) throw new StrategyError(diagnostics);
  return program;
}

/** The part of a panel that a strategy asks for. */
export function universeOf(program: Program, panel: Panel): Panel {
  const { universe } = program.ast;
  if (!universe.length) return panel;
  const chosen = selectAssets(panel, (a) => universe.includes(a.class));
  if (!chosen.assets.length) {
    throw new Error(`This dataset has no assets of class ${universe.join(' or ')}.`);
  }
  return chosen;
}

/**
 * Signal values for every asset and day. `panel` must already be limited to the universe.
 * Days before the end of the warm-up are always missing.
 */
export function evaluate(
  program: Program,
  panel: Panel,
  options: { backend?: 'wasm' | 'interpreter'; cache?: ResultCache } = {},
): Float64Array {
  const { nodes, output } = program;
  const assets = panel.assets.length;
  const t = panel.days.length;
  const out =
    options.backend === 'interpreter'
      ? interpret(nodes, output, panel, options.cache)
      : compileWasm(nodes, output, assets, t).run(panel);
  const quiet = Math.min(program.warmup, t);
  for (let a = 0; a < assets; a++) out.fill(Number.NaN, a * t, a * t + quiet);
  return out;
}

export function wasmStats(program: Program, panel: Panel): CompiledStats {
  return compileWasm(program.nodes, program.output, panel.assets.length, panel.days.length).stats;
}
