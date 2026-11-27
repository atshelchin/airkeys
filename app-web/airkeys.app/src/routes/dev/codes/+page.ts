// A bench for testing a phone's camera against the web app's codes: the development server
// only (`bun run dev`, then /dev/codes/). Not built into the site.
import { dev } from '$app/env';
import { error } from '@sveltejs/kit';

export const prerender = false;
// it plays in the browser alone
export const ssr = false;

export function load() {
	if (!dev) error(404, 'Not found');
}
