// Playback rates (add-viewer-interaction-and-text-fills, design D5): the ones the core's transport accepts.

export const PLAYBACK_RATES: number[] = [0.5, 1, 1.25, 1.5, 2];

/** Audio is heard at 1× only (no licence-approved pitch-kept stretcher yet; `ove_playback::audible_at_rate`). */
export function audibleAt(rate: number): boolean {
  return Math.abs(rate - 1) < 1e-9;
}

export function rateLabel(rate: number): string {
  return `${rate}×`;
}
