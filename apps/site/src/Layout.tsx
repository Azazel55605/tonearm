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
    const target = hash ? document.getElementById(decodeURIComponent(hash.slice(1))) : null;
    if (target) target.scrollIntoView();
    else window.scrollTo(0, 0);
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
