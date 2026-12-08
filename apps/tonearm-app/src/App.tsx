import { inTauri } from "./bridge";
import { DemoApp } from "./DemoApp";
import { TonearmApp } from "./TonearmApp";

/** Inside Tauri: the real app. In a plain browser (UI development): the sample library. */
export function App() {
  return inTauri() ? <TonearmApp /> : <DemoApp />;
}
