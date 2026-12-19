export const repository = "Azazel55605/tonearm";
export const repo = `https://github.com/${repository}`;
export const releasePath = "/api/releases/latest";
/** A file or folder in the repository on GitHub. */
export const repoFile = (path: string) => `${repo}/blob/main/${path}`;
