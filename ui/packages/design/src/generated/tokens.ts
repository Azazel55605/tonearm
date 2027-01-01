// Generated from ui/packages/design/tokens.json by scripts/build-tokens.ts. Do not edit.

export const tokens = {
  "color": {
    "base": {
      "plinth": "#141312",
      "plinthDeep": "#0d0c0b",
      "plinthRaised": "#1c1a18",
      "well": "rgba(0, 0, 0, 0.22)"
    },
    "text": {
      "primary": "#f0ebe4",
      "secondary": "#bab2a8",
      "tertiary": "#aca49c",
      "disabled": "#6b655f",
      "max": "#ffffff"
    },
    "accent": {
      "default": "#a3c2de",
      "strong": "#c6d9eb",
      "on": "#0f161d",
      "wash": "rgba(163, 194, 222, 0.14)"
    },
    "status": {
      "bitPerfect": "#7dd39f",
      "unknown": "#aea79f",
      "modified": "#eca94e",
      "problem": "#f6857a"
    },
    "receiver": {
      "playing": "#7cc7e0",
      "available": "#a9d27e",
      "busy": "#e9b562",
      "offline": "#ef9488",
      "unknown": "#aea79f"
    },
    "line": {
      "hairline": "rgba(255, 246, 236, 0.08)",
      "strong": "rgba(255, 246, 236, 0.16)"
    },
    "shadow": {
      "strong": "rgba(0, 0, 0, 0.8)",
      "soft": "rgba(0, 0, 0, 0.5)"
    },
    "scrim": "rgba(8, 7, 6, 0.55)"
  },
  "glass": {
    "tint": {
      "thin": "rgba(26, 23, 21, 0.72)",
      "regular": "rgba(24, 22, 20, 0.76)",
      "thick": "rgba(20, 18, 17, 0.82)"
    },
    "blur": {
      "thin": "16px",
      "regular": "28px",
      "thick": "44px"
    },
    "defaultTransparency": 65,
    "saturate": "165%",
    "transmission": 0.4,
    "overlayTransmission": 0.16,
    "attenuation": "darken",
    "defaultGrainStrength": 35,
    "grainTile": "512px",
    "grainHighlight": "rgba(255, 255, 255, 0.04)",
    "edge": "rgba(255, 246, 236, 0.10)",
    "specular": "rgba(255, 250, 244, 0.30)",
    "sheen": "rgba(255, 250, 244, 0.035)",
    "shadow": "0 30px 80px -24px rgba(0, 0, 0, 0.65), 0 2px 6px rgba(0, 0, 0, 0.25)",
    "innerLight": "rgba(255, 250, 244, 0.07)",
    "rim": {
      "bright": "rgba(255, 250, 244, 0.55)",
      "dim": "rgba(255, 250, 244, 0.16)"
    },
    "artMix": "14%",
    "artDarken": "60%",
    "rimArtMix": "55%"
  },
  "ambient": {
    "opacity": 0.22,
    "blur": "72px",
    "saturate": "150%",
    "scale": 1.2,
    "artMix": "35%"
  },
  "art": {
    "dominant": "#1c1a18",
    "vibrant": "#8a7f74",
    "glowBlur": "48px",
    "glowSaturate": "160%"
  },
  "immersive": {
    "opacity": 0.55,
    "blur": "90px",
    "saturate": "160%",
    "scale": 1.4,
    "fieldOpacity": 0.35,
    "scrim": "rgba(13, 12, 11, 0.56)",
    "drift": "38s"
  },
  "font": {
    "family": {
      "display": "'Bricolage Grotesque Variable', 'Bricolage Grotesque', ui-sans-serif, system-ui, sans-serif",
      "body": "'Hanken Grotesk Variable', 'Hanken Grotesk', ui-sans-serif, system-ui, sans-serif",
      "mono": "'Martian Mono Variable', 'Martian Mono', ui-monospace, 'SFMono-Regular', monospace"
    },
    "size": {
      "micro": "0.6875rem",
      "caption": "0.75rem",
      "small": "0.8125rem",
      "body": "0.9375rem",
      "bodyLarge": "1.0625rem",
      "title": "1.375rem",
      "headline": "1.875rem",
      "display": "2.75rem",
      "hero": "4rem"
    },
    "weight": {
      "regular": "400",
      "medium": "500",
      "semibold": "600",
      "bold": "700"
    },
    "leading": {
      "tight": "1.1",
      "snug": "1.3",
      "normal": "1.5"
    },
    "tracking": {
      "display": "-0.025em",
      "normal": "0",
      "label": "0.06em"
    }
  },
  "space": {
    "0": "0",
    "1": "4px",
    "2": "8px",
    "3": "12px",
    "4": "16px",
    "5": "20px",
    "6": "24px",
    "8": "32px",
    "10": "40px",
    "12": "48px",
    "16": "64px",
    "20": "80px"
  },
  "radius": {
    "xs": "6px",
    "sm": "10px",
    "md": "16px",
    "lg": "24px",
    "xl": "32px",
    "pill": "999px"
  },
  "motion": {
    "duration": {
      "fast": "140ms",
      "base": "240ms",
      "slow": "420ms",
      "art": "700ms"
    },
    "loop": {
      "meter": "1100ms",
      "pulse": "900ms",
      "busy": "1400ms"
    },
    "easing": {
      "standard": "cubic-bezier(0.2, 0, 0, 1)",
      "liquid": "cubic-bezier(0.34, 1.32, 0.42, 1)",
      "exit": "cubic-bezier(0.4, 0, 1, 1)"
    }
  },
  "layout": {
    "sidebar": "264px",
    "playerBar": "88px",
    "miniPlayer": "64px",
    "tabBar": "64px",
    "touchTarget": "44px",
    "contentMax": "1440px"
  },
  "z": {
    "base": "0",
    "sticky": "10",
    "player": "20",
    "sheet": "40",
    "dialog": "50",
    "toast": "60"
  }
} as const;

export type Tokens = typeof tokens;

/** Opaque glass fallbacks (tint composited over the plinth). */
export const glassSolid = {
  "thin": "#181614",
  "regular": "#171514",
  "thick": "#141211"
} as const;
