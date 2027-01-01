import { createContext, memo, useContext, useEffect, useState } from "react";
import { Check, Copy, Download } from "lucide-react";
import { Button, Glass, Segmented } from "@tonearm/design";
import { releasePath, repo, repoFile } from "../links";
import type { Release } from "../releases";

const images = [
  {
    value: "full",
    label: "Full",
    tag: "latest",
    detail: "Includes FFmpeg for transcoding and TV displays.",
  },
  {
    value: "slim",
    label: "Slim",
    tag: "latest-slim",
    detail: "Streams original files without FFmpeg.",
  },
  {
    value: "nvidia",
    label: "NVIDIA",
    tag: "latest-nvidia",
    detail:
      "FFmpeg with NVIDIA hardware encoding. Needs an amd64 host with the NVIDIA Container Toolkit.",
  },
] as const;

type Image = (typeof images)[number]["value"];

function compose(image: Image) {
  const gpu =
    image === "nvidia"
      ? `
    environment:
      NVIDIA_DRIVER_CAPABILITIES: compute,video,utility
    deploy:
      resources:
        reservations:
          devices:
            - driver: nvidia
              count: 1
              capabilities: [gpu]`
      : "";
  return `services:
  tonearm:
    image: ghcr.io/azazel55605/tonearm:${images.find((item) => item.value === image)?.tag}
    container_name: tonearm
    restart: unless-stopped
    network_mode: host${gpu}
    volumes:
      - ./config:/config
      - /path/to/music:/music:ro`;
}

type CopyState = "idle" | "copied" | "failed";

function CopyCompose({ text }: { text: string }) {
  const [state, setState] = useState<CopyState>("idle");
  useEffect(() => {
    if (state === "idle") return;
    const timer = setTimeout(() => setState("idle"), 2000);
    return () => clearTimeout(timer);
  }, [state]);
  const copy = () => {
    if (!navigator.clipboard) {
      setState("failed");
      return;
    }
    navigator.clipboard.writeText(text).then(
      () => setState("copied"),
      () => setState("failed"),
    );
  };
  return (
    <>
      <Button
        size="sm"
        className="site-code__copy"
        icon={state === "copied" ? <Check size={16} /> : <Copy size={16} />}
        onClick={copy}
      >
        {state === "copied" ? "Copied" : "Copy"}
      </Button>
      <span className="ta-visually-hidden" role="status">
        {state === "copied"
          ? "Compose file copied"
          : state === "failed"
            ? "Select the text to copy it"
            : ""}
      </span>
    </>
  );
}

function Server() {
  const [image, setImage] = useState<Image>("full");
  const chosen = images.find((item) => item.value === image) ?? images[0];
  const text = compose(image);
  return (
    <Glass level="regular" className="site-get__card">
      <h3 className="ta-title">The server</h3>
      <Segmented<Image>
        label="Server image"
        className="site-images"
        options={images}
        value={image}
        onChange={setImage}
      />
      <p className="site-image">
        <code className="site-image__tag">{chosen.tag}</code>
        <span className="ta-secondary">{chosen.detail}</span>
      </p>
      <div className="site-code__wrap">
        <pre className="site-code" tabIndex={0} key={image}>
          <code>{text}</code>
        </pre>
        <CopyCompose key={`copy-${image}`} text={text} />
      </div>
      {image === "nvidia" ? (
        <a href={`${repo}#nvidia-acceleration-in-docker`}>Set up NVIDIA acceleration</a>
      ) : (
        <a href={repoFile("docker-compose.example.yml")}>See the full Compose example</a>
      )}
    </Glass>
  );
}

const platforms = [
  { name: "Windows", formats: ["EXE", "MSI"], detail: "64-bit Intel and AMD" },
  { name: "Linux", formats: ["DEB", "RPM", "tar.xz"], detail: "x86_64" },
  { name: "Android", formats: ["APK"] },
];

function Installers({ tag, files }: Release) {
  return (
    <>
      {platforms.map(({ name, formats, detail }) => {
        const packages = formats.map((format) => ({
          format,
          file: files.find((f) => f.toLowerCase().endsWith(`.${format.toLowerCase()}`)),
        }));
        if (!packages.some((item) => item.file)) return null;
        return (
          <div className="site-download" key={name}>
            <div>
              <h4>{name}</h4>
              {detail && <p className="ta-secondary">{detail}</p>}
            </div>
            <div className="site-actions">
              {packages.map(
                ({ file, format }) =>
                  file && (
                    <a
                      key={file}
                      className="ta-button"
                      data-variant="glass"
                      data-size="md"
                      href={`${repo}/releases/download/${tag}/${encodeURIComponent(file)}`}
                      aria-label={`Download ${name} ${format}`}
                    >
                      <Download aria-hidden="true" size={16} />
                      {format}
                    </a>
                  ),
              )}
            </div>
          </div>
        );
      })}
    </>
  );
}

export const ReleaseSnapshot = createContext<Release | null>(null);

function archRecipe(release: Release | null) {
  if (release?.arch) return `${repo}/releases/download/${release.tag}/PKGBUILD`;
  // The v0.1.5 tag predates the release asset. Its original recipe skips
  // verification. The checked-in copy pins that archive's SHA-256.
  return release?.tag === "v0.1.5" ? repoFile("packaging/arch/tonearm/PKGBUILD") : null;
}

function Downloads() {
  const snapshot = useContext(ReleaseSnapshot);
  const [release, setRelease] = useState(snapshot);
  const recipe = archRecipe(release);
  useEffect(() => {
    const controller = new AbortController();
    void fetch(releasePath, { signal: controller.signal })
      .then(async (response) => {
        if (!response.ok) return;
        const result: Release | null = await response.json();
        if (!result || !Array.isArray(result.files) || controller.signal.aborted) return;
        // The edge cache can predate the build, or catch a tag mid-upload.
        // Both sources use stable vMAJOR.MINOR.PATCH tags.
        if (
          snapshot?.files.length &&
          (!result.files.length ||
            result.tag.localeCompare(snapshot.tag, "en", { numeric: true }) < 0)
        )
          return;
        setRelease(result);
      })
      .catch(() => {
        // Keep the pre-rendered links available if the release check fails.
      });
    return () => controller.abort();
  }, [snapshot]);

  return (
    <Glass level="regular" className="site-get__card">
      <div className="site-download">
        <h3 className="ta-title">The apps</h3>
        <a href={release ? `${repo}/releases/tag/${release.tag}` : `${repo}/releases`}>
          {release ? `Release ${release.tag}` : "Releases on GitHub"}
        </a>
      </div>
      {release?.files.length ? (
        <Installers {...release} />
      ) : (
        <p className="ta-secondary">
          Check GitHub for installers or build Tonearm from source for Windows, Linux and Android.
        </p>
      )}
      <div className="site-download">
        <div>
          <h4>Arch Linux</h4>
          <p className="ta-secondary">x86_64 and ARM64</p>
        </div>
        <div className="site-actions">
          {recipe && <a href={recipe}>Release PKGBUILD</a>}
          <a href={repoFile("packaging/arch/tonearm-git/PKGBUILD")}>Git PKGBUILD</a>
        </div>
      </div>
      <a href={repoFile("docs/development.md")}>Build the apps from source</a>
    </Glass>
  );
}

export const GetIt = memo(function GetIt() {
  return (
    <section id="get-it" className="site-section" aria-labelledby="get-it-title">
      <div className="site-section__intro">
        <h2 id="get-it-title" className="ta-headline">
          Get Tonearm
        </h2>
        <p className="ta-secondary">
          Play local files with the app alone. A short guide helps with the first start, and you can
          skip it. To stream your library, start the server with Docker Compose and open its admin
          page on port 8350.
        </p>
      </div>
      <div className="site-get">
        <Downloads />
        <Server />
      </div>
    </section>
  );
});
