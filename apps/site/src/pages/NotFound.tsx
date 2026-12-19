import { AmbientBackdrop } from "@tonearm/design";
import { Link } from "react-router";

export function NotFound() {
  return (
    <>
      <AmbientBackdrop />
      <main className="site site-page">
        <article className="site-prose">
          <h1 className="ta-display" tabIndex={-1}>
            Page not found
          </h1>
          <p className="ta-secondary">
            This page doesn't exist. <Link to="/">Go to the Tonearm home page</Link>.
          </p>
        </article>
      </main>
    </>
  );
}
