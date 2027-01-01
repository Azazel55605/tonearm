/** A page the build writes to its own HTML file. */
export interface PageMeta {
  path: string;
  file: string;
  title: string;
  description: string;
}

const notFound: PageMeta = {
  path: "/404",
  file: "404.html",
  title: "Page not found — Tonearm",
  description:
    "This page doesn't exist. Tonearm is a bit-perfect music player for your own library.",
};

export const pages: PageMeta[] = [
  {
    path: "/",
    file: "index.html",
    title: "Tonearm — a bit-perfect music player for your own library",
    description:
      "Tonearm plays your music exactly as it was recorded, on desktop, phone and network speakers, from your own server.",
  },
  {
    path: "/privacy",
    file: "privacy.html",
    title: "Privacy — Tonearm",
    description:
      "How Tonearm handles your music, listening history and optional connections to other services.",
  },
  notFound,
];

/** Head text for a path; unknown paths get the not-found page's. */
export const metaFor = (pathname: string): PageMeta => {
  const path = pathname.length > 1 && pathname.endsWith("/") ? pathname.slice(0, -1) : pathname;
  return pages.find((p) => p.path === path) ?? notFound;
};
