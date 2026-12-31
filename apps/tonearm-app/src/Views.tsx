/** One page with several views: a shared heading and tabs, such as History with Plays and Stats. */
import { createContext, useContext, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Tabs } from "@tonearm/design";
import { Head } from "./screens";

/** Where the open view's buttons go; undefined outside a page with views. */
const ToolSlot = createContext<HTMLElement | null | undefined>(undefined);

/** The open view's own buttons, beside the page heading. */
export function ViewTools({ children }: { children: ReactNode }) {
  const slot = useContext(ToolSlot);
  if (slot === undefined) return <div className="app-library-head__tools">{children}</div>;
  return slot && createPortal(children, slot);
}

/** The heading of a screen that also shows as a view, where the page's heading and tab name it. */
export function ViewTitle({ title }: { title: string }) {
  return useContext(ToolSlot) === undefined ? <Head title={title} /> : null;
}

export function Views<T extends string>({
  title,
  picker,
  views,
  value,
  onChange,
  children,
}: {
  title: string;
  /** Server or This device; left out on phones, where the You tab has it. */
  picker?: ReactNode;
  views: readonly { id: T; label: string }[];
  value: T;
  onChange: (id: T) => void;
  /** The open view. */
  children: ReactNode;
}) {
  const [slot, setSlot] = useState<HTMLElement | null>(null);
  return (
    <ToolSlot.Provider value={slot}>
      <div className="app-library-head app-you-head">
        <div className="app-library-head__title">
          <Head title={title} />
          {picker}
        </div>
        <div className="app-library-head__tools app-view-tools" ref={setSlot} />
      </div>
      <Tabs<T>
        label={`${title} views`}
        className="app-library-tabs"
        value={value}
        onChange={onChange}
        tabs={views.map((v) => ({ ...v, content: v.id === value ? children : null }))}
      />
    </ToolSlot.Provider>
  );
}
