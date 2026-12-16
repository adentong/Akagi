// `mahgen` ships its typings under dist/types but its package.json `exports`
// does not map a `types` condition, so TypeScript can't resolve them. Declare
// the small surface the app imports directly.
declare module 'mahgen' {
  export class Mahgen {
    static render(seq: string, river: boolean): Promise<string>
  }
  export class MahgenElement extends HTMLElement {}
  export class ParseError extends Error {}
  export const ErrorCode: Record<string, unknown>
}
