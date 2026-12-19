import { useEffect } from "react";
import { Outlet, useLocation, useNavigationType } from "react-router";
import { Footer } from "./sections/Footer";
import { metaFor } from "./pages";

/** Shared frame for every page: the page itself, then the footer. */
export function Layout() {
  const { pathname, hash } = useLocation();
  const navigation = useNavigationType();

  // Links and redirects start at the top (or at their #target); back and forward keep the
  // browser's own scroll restoration.
  useEffect(() => {
    if (navigation === "POP") return;
    let target: HTMLElement | null = null;
    try {
      target = hash ? document.getElementById(decodeURIComponent(hash.slice(1))) : null;
    } catch {
      // A malformed escape such as #%E0 has no target; start at the top.
    }
    if (target) {
      target.scrollIntoView();
    } else {
      window.scrollTo(0, 0);
      // Move focus to the new page, so keyboard and screen reader users start at its heading.
      document.querySelector("h1")?.focus({ preventScroll: true });
    }
  }, [pathname, hash, navigation]);

  useEffect(() => {
    const meta = metaFor(pathname);
    document.title = meta.title;
    document.querySelector('meta[name="description"]')?.setAttribute("content", meta.description);
  }, [pathname]);

  return (
    <>
      <Outlet />
      <Footer />
    </>
  );
}
