// How the web app shows a message as Lumen Code: its grid in an area of the window, as the Lumen
// Code reference sender lays it out at its low density, and its frame rate at each speed. Every
// speed is plain Lumen Code v1 in four colours with 16 % parity and the same cells, so any reader
// reads it; the speeds differ in frame rate only: Slow up to 12 frames a second, Fast 20, Ultra
// 30. (The reference's medium and high densities gave cells that neither the Lumen Code app nor
// Airkeys read on a Redmi K40 held upright.)
//
// Whatever the message's size, the grid is the full density (`full`). (The phone's own codes keep
// larger cells for a short message, core/app/src/plan.rs: a laptop's webcam films them from
// across a desk.)
import {
	MAX_DIM,
	MIN_DIM,
	chooseCodeword,
	codewordsPerFrame,
	makeLayout
} from 'lumen-code/src/core/layout.js';
import { packetDataSize } from 'lumen-code/src/core/frame.js';
import type { Speed } from './speed';
export { SPEEDS, isSpeed, type Speed } from './speed';

/** Four colours at every speed. */
export const MODE = 1;
/** 16 % parity at every speed (the reference sender's default). */
export const ECC = 1;
/** Cells of quiet zone a side. */
export const QUIET = 2;
const MAX_ASPECT = 2.4; // Lumen's limit, long side to short
/** The reference sender's low density (its `DENSITY.low`), at every speed. */
export const DENSITY = 0.72;
/** Each speed's most frames a second. */
export const SPEED: Record<Speed, { maxFps: number }> = {
	slow: { maxFps: 12 },
	fast: { maxFps: 20 },
	ultra: { maxFps: 30 }
};

/** Frames a second at `speed` on a screen refreshing `refreshHz` times a second: the refresh
 * rate divided by the smallest whole number that brings it to the speed's most or under, so
 * every frame stays up for the same number of refreshes (Fast: 20 on 60 or 120 Hz, 18 on 90 or
 * 144; Ultra: 30, 30, 30, 28.8). A slower screen plays at its own rate. Within 1 % counts as
 * equal; an unknown rate (0) as 60 Hz. */
export function fps(speed: Speed, refreshHz: number): number {
	const hz = Number.isFinite(refreshHz) && refreshHz >= 1 ? refreshHz : 60;
	return hz / Math.max(1, Math.ceil(hz / SPEED[speed].maxFps - 0.01));
}

/** A grid and how it is drawn: X × Y cells, `s` device pixels a cell. */
export interface Geometry {
	X: number;
	Y: number;
	s: number;
}

/** The part of an area (CSS pixels) the code fills, in device pixels: a margin of 6 px a side,
 * and long to short at most 2.4 (the reference sender's `computeGeometry`). */
function usable(areaW: number, areaH: number, dpr: number): [number, number, number] {
	const pad = 6;
	const cssW = Math.max(100, areaW - 2 * pad);
	const cssH = Math.max(100, areaH - 2 * pad);
	const boxW = Math.min(cssW, cssH * MAX_ASPECT);
	const boxH = Math.min(cssH, cssW * MAX_ASPECT);
	return [Math.floor(boxW * dpr), Math.floor(boxH * dpr), Math.min(boxW, boxH)];
}

/** The full density in an area of `areaW` × `areaH` CSS pixels, exactly as the Lumen Code
 * reference sender lays it out at its low density: about one cell per 0.75 mm across the short
 * side, held to 52–150 (what a camera's picture resolves), times `DENSITY`; cells a whole number
 * of device pixels; the area's shape; Lumen's limits (40 to 511 a side). The same at every
 * speed. */
export function full(areaW: number, areaH: number, dpr: number, mmPerCss: number): Geometry {
	const [devW, devH, shortCss] = usable(areaW, areaH, dpr);
	const shortMm = shortCss * mmPerCss;
	const base = Math.max(52, Math.min(150, Math.round(shortMm / 0.75)));
	const target = Math.round(base * DENSITY);
	const shortDev = Math.min(devW, devH);
	let s = Math.max(3, Math.round(shortDev / (target + 2 * QUIET)));
	let X = 0;
	let Y = 0;
	const fit = () => {
		X = Math.floor(devW / s) - 2 * QUIET;
		Y = Math.floor(devH / s) - 2 * QUIET;
		if (X > Y * MAX_ASPECT) X = Math.floor(Y * MAX_ASPECT);
		if (Y > X * MAX_ASPECT) Y = Math.floor(X * MAX_ASPECT);
	};
	fit();
	while ((X > MAX_DIM || Y > MAX_DIM) && s < 64) {
		s++;
		fit();
	}
	while ((X < MIN_DIM || Y < MIN_DIM) && s > 2) {
		s--;
		fit();
	}
	return {
		X: Math.max(MIN_DIM, Math.min(MAX_DIM, X)),
		Y: Math.max(MIN_DIM, Math.min(MAX_DIM, Y)),
		s
	};
}

/** File bytes a frame carries on an X × Y grid. */
export function bytesPerFrame(X: number, Y: number): number {
	const layout = makeLayout(X, Y);
	const { n, nsym } = chooseCodeword(layout, MODE, ECC);
	return codewordsPerFrame(layout, MODE, n) * packetDataSize(n, nsym);
}

/** Millimetres a CSS pixel, as the Lumen reference sender estimates it: a browser does not say. */
export function mmPerCssPx(coarse: boolean, minScreen: number): number {
	if (coarse && minScreen < 520) return 0.165; // a phone
	if (coarse) return 0.2; // a tablet
	return 0.25; // a laptop or a desktop
}

/** The screen's refresh rate, from the gaps between 40 animation frames (the median, so a late
 * frame does not count), held to a known rate when near one; 60 while unknown, or when the page
 * is in the background (throttled). */
export function measureRefresh(): Promise<number> {
	return new Promise((resolve) => {
		const gaps: number[] = [];
		let last = 0;
		const step = (ts: number) => {
			if (last) gaps.push(ts - last);
			last = ts;
			if (gaps.length < 40) return void requestAnimationFrame(step);
			gaps.sort((a, b) => a - b);
			const hz = 1000 / Math.max(1, gaps[20]);
			if (hz < 40) return resolve(60);
			const known = [48, 50, 60, 72, 75, 90, 100, 120, 144, 165, 180, 200, 240].find(
				(r) => Math.abs(hz - r) <= 0.03 * r
			);
			resolve(known ?? Math.round(hz));
		};
		requestAnimationFrame(step);
	});
}
