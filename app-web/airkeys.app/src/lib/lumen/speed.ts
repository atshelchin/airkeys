// The speeds a code plays at (plan.ts says what each is). Apart from plan.ts, so that keeping the
// choice (state.svelte.ts) does not load Lumen Code.
export type Speed = 'slow' | 'fast' | 'ultra';
export const SPEEDS: Speed[] = ['slow', 'fast', 'ultra'];
export const isSpeed = (v: unknown): v is Speed => SPEEDS.includes(v as Speed);
