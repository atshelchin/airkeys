/** Site-wide settings of airkeys.app. */
export const site = {
	url: 'https://airkeys.app',
	repository: 'https://github.com/atshelchin/airkeys',
	/** The SHA-256 digest of the Android app's signing certificate, as apksigner prints it: the
	 *  same in every release. Empty until the first release is out; the site then says that
	 *  the first release is in preparation (docs/RELEASING.md). */
	certificate: '',
	/** Who makes and runs Airkeys, an individual developer: named in the terms, the privacy
	 *  policy and the footers. */
	operator: { name: 'Shelchin', url: 'https://github.com/atshelchin' },
	/** The operator's address: security reports (SECURITY.md) and questions about the policies. */
	email: 'hi@shelchin.com',
	/** Visit counting (Rybbit) on the site's pages only, never in the web companion. */
	analytics: { src: 'https://tj.appsdata.org/api/script.js', siteId: '609294662431' }
};

/** Whether the Android app can be downloaded yet. */
export const released = site.certificate !== '';

/** A file in the repository, with an optional #anchor. */
export const repoFile = (path: string) => `${site.repository}/blob/main/${path}`;

/** The Android app, attached to every GitHub release (.github/workflows/release.yml). */
export const android = {
	download: `${site.repository}/releases/latest/download/airkeys-android.apk`,
	release: `${site.repository}/releases/latest`
};

/** The browser extension, attached to every GitHub release (.github/workflows/release.yml). */
export const extension = {
	download: `${site.repository}/releases/latest/download/airkeys-extension.zip`,
	releases: `${site.repository}/releases`
};

/** Where vulnerabilities are reported, privately (SECURITY.md). */
export const securityReport = `${site.repository}/security/advisories/new`;
