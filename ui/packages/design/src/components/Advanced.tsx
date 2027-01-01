import type { ReactNode } from "react";
import { ChevronRight } from "lucide-react";

/** Options most people never need, folded away at the end of a settings card. */
export function Advanced({
  children,
  label = "Advanced",
}: {
  children: ReactNode;
  label?: string;
}) {
  return (
    <details className="ta-advanced">
      <summary>
        <ChevronRight size={16} aria-hidden="true" />
        {label}
      </summary>
      <div className="ta-advanced__body">{children}</div>
    </details>
  );
}
