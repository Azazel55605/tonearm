import { Fragment } from "react";

/** A path that breaks after its slashes, so a folder's name stays in one piece. */
export function FilePath({ path, className }: { path: string; className?: string }) {
  return (
    <span className={["admin-file-path", className].filter(Boolean).join(" ")}>
      {path.split(/(?<=[/\\])/).map((part, i) => (
        <Fragment key={i}>
          {i > 0 && <wbr />}
          {part}
        </Fragment>
      ))}
    </span>
  );
}
