import { repo, repoFile } from "../links";

export function Footer() {
  return (
    <footer className="site-footer ta-secondary">
      <p>Tonearm is free software under the MIT licence.</p>
      <nav aria-label="Project">
        <a href={repo}>GitHub</a>
        <a href={repoFile("README.md")}>Documentation</a>
      </nav>
    </footer>
  );
}
