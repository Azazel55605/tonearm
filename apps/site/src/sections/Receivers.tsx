import { memo } from "react";
import { Glass, ReceiverStatusBadge, type ReceiverStatus } from "@tonearm/design";

const receivers: { name: string; kind: string; status: ReceiverStatus }[] = [
  { name: "Living room", kind: "UPnP/DLNA", status: "playing" },
  { name: "Kitchen", kind: "Chromecast", status: "available" },
  { name: "Study computer", kind: "Tonearm Connect", status: "available" },
];

export const Receivers = memo(function Receivers() {
  return (
    <section id="receivers" className="site-section" aria-labelledby="receivers-title">
      <div className="site-section__intro">
        <h2 id="receivers-title" className="ta-headline">
          Play to anything
        </h2>
        <p className="ta-secondary">
          Send music to UPnP/DLNA speakers and Chromecast devices on your network, or to another
          computer or phone running Tonearm with Tonearm Connect. Anyone with access to your server
          can join a receiver's queue and control it.
        </p>
      </div>
      <Glass level="regular" className="site-receivers">
        <ul role="list">
          {receivers.map((r) => (
            <li key={r.name} className="site-receiver">
              <span>
                <span className="site-receiver__name">{r.name}</span>
                <span className="ta-secondary">{r.kind}</span>
              </span>
              <ReceiverStatusBadge status={r.status} />
            </li>
          ))}
        </ul>
      </Glass>
    </section>
  );
});
