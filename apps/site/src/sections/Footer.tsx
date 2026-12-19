import { memo } from "react";
import { repo, repoFile } from "../links";

export const Footer = memo(function Footer() {
  return (
    <footer className="site-footer ta-secondary">
      <p>
        Tonearm is free software under the <a href={repoFile("LICENSE")}>MIT licence</a>.
      </p>
      <nav aria-label="Project">
        <a href={repo}>GitHub</a>
        <a href={repoFile("README.md")}>Documentation</a>
      </nav>
    </footer>
  );
});
