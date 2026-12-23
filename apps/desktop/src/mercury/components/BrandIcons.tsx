import type { CSSProperties } from "react";

export type BrandAppId =
  | "google_gmail"
  | "google_calendar"
  | "google_drive"
  | "microsoft_365"
  | "github"
  | "linear"
  | "slack"
  | "notion"
  | "apple_notes"
  | "imessage"
  | "apple_reminders"
  | "things3"
  | "obsidian"
  | "whatsapp"
  | "apple_podcasts"
  | "local_folders"
  | "claude-desktop"
  | "claude-code"
  | "cursor"
  | "windsurf"
  | "universal-http"
  | "enterprise_brain"
  | "mercury"
  | string;

interface BrandMeta {
  accent: string;
  bg: string;
  label: string;
}

const BRAND_META: Record<string, BrandMeta> = {
  google_gmail: { accent: "#EA4335", bg: "rgba(234, 67, 53, 0.12)", label: "Gmail" },
  google_calendar: { accent: "#4285F4", bg: "rgba(66, 133, 244, 0.13)", label: "Google Calendar" },
  google_drive: { accent: "#0F9D58", bg: "rgba(15, 157, 88, 0.12)", label: "Google Drive" },
  microsoft_365: { accent: "#00A4EF", bg: "rgba(0, 164, 239, 0.13)", label: "Microsoft 365" },
  github: { accent: "#E6EDF3", bg: "rgba(230, 237, 243, 0.10)", label: "GitHub" },
  linear: { accent: "#5E6AD2", bg: "rgba(94, 106, 210, 0.16)", label: "Linear" },
  slack: { accent: "#E01E5A", bg: "rgba(54, 197, 240, 0.12)", label: "Slack" },
  notion: { accent: "#E9EEEA", bg: "rgba(233, 238, 234, 0.10)", label: "Notion" },
  apple_notes: { accent: "#FFCC00", bg: "rgba(255, 204, 0, 0.14)", label: "Apple Notes" },
  imessage: { accent: "#34C759", bg: "rgba(52, 199, 89, 0.15)", label: "Apple Messages" },
  apple_reminders: { accent: "#007AFF", bg: "rgba(0, 122, 255, 0.14)", label: "Apple Reminders" },
  things3: { accent: "#2D7BF0", bg: "rgba(45, 123, 240, 0.16)", label: "Things 3" },
  obsidian: { accent: "#9E6EFF", bg: "rgba(158, 110, 255, 0.16)", label: "Obsidian" },
  whatsapp: { accent: "#25D366", bg: "rgba(37, 211, 102, 0.15)", label: "WhatsApp" },
  apple_podcasts: { accent: "#B150E2", bg: "rgba(177, 80, 226, 0.16)", label: "Apple Podcasts" },
  local_folders: { accent: "#38BDF8", bg: "rgba(56, 189, 248, 0.14)", label: "Local Folders" },
  "claude-desktop": { accent: "#D97757", bg: "rgba(217, 119, 87, 0.15)", label: "Claude Desktop" },
  "claude-code": { accent: "#D97757", bg: "rgba(217, 119, 87, 0.15)", label: "Claude Code" },
  cursor: { accent: "#A3B8C2", bg: "rgba(233, 238, 234, 0.10)", label: "Cursor IDE" },
  windsurf: { accent: "#09B6A2", bg: "rgba(9, 182, 162, 0.15)", label: "Windsurf" },
  "universal-http": { accent: "#C7DF4E", bg: "rgba(199, 223, 78, 0.14)", label: "Other AI apps" },
  enterprise_brain: { accent: "#FF9A62", bg: "rgba(255, 154, 98, 0.15)", label: "Enterprise Brain" },
  mercury: { accent: "#C7DF4E", bg: "rgba(199, 223, 78, 0.14)", label: "Mercury Brain" },
};

export function brandMeta(id: BrandAppId): BrandMeta {
  return (
    BRAND_META[id] ?? {
      accent: "#7BB5C2",
      bg: "rgba(123, 181, 194, 0.13)",
      label: id,
    }
  );
}

interface AppBrandIconProps {
  id: BrandAppId;
  size?: number;
  className?: string;
}

/** Crisp, recognizable official-style vector app logos for all cloud OAuth, macOS, and MCP apps. */
export function AppBrandIcon({ id, size = 22, className }: AppBrandIconProps) {
  const common = {
    width: size,
    height: size,
    viewBox: "0 0 24 24",
    fill: "none",
    xmlns: "http://www.w3.org/2000/svg",
    className,
    "aria-hidden": true as const,
  };

  switch (id) {
    case "google_gmail":
    case "gmail":
      return (
        <svg {...common}>
          <path
            d="M2.2 6.8C2.2 5.47 3.72 4.71 4.78 5.51L12 10.95L19.22 5.51C20.28 4.71 21.8 5.47 21.8 6.8V18.2C21.8 19.08 21.08 19.8 20.2 19.8H17.6V10.6L12 14.8L6.4 10.6V19.8H3.8C2.92 19.8 2.2 19.08 2.2 18.2V6.8Z"
            fill="#EA4335"
          />
          <path d="M2.2 8.2V18.2C2.2 19.08 2.92 19.8 3.8 19.8H6.4V10.6L2.2 8.2Z" fill="#4285F4" />
          <path d="M21.8 8.2V18.2C21.8 19.08 21.08 19.8 20.2 19.8H17.6V10.6L21.8 8.2Z" fill="#34A853" />
          <path
            d="M17.6 10.6V5.95L19.22 4.73C20.28 3.93 21.8 4.69 21.8 6.02V8.2L17.6 10.6Z"
            fill="#FBBC04"
          />
          <path
            d="M6.4 10.6V5.95L4.78 4.73C3.72 3.93 2.2 4.69 2.2 6.02V8.2L6.4 10.6Z"
            fill="#C5221F"
          />
        </svg>
      );

    case "google_calendar":
    case "calendar":
      return (
        <svg {...common}>
          <rect x="3" y="3" width="18" height="18" rx="3.4" fill="#FFFFFF" />
          <path d="M3 6.4C3 4.52 4.52 3 6.4 3H17.6V7.2H7.2V17.6H3V6.4Z" fill="#4285F4" />
          <path d="M17.6 3C19.48 3 21 4.52 21 6.4V16.8H17.6V3Z" fill="#FBBC04" />
          <path d="M3 17.6H16.8V21H6.4C4.52 21 3 19.48 3 17.6Z" fill="#34A853" />
          <path d="M16.8 16.8H21L16.8 21V16.8Z" fill="#EA4335" />
          <path
            d="M9.05 11.15C9.05 10.55 9.52 10.1 10.22 10.1C10.88 10.1 11.35 10.5 11.35 11.06C11.35 11.54 11.01 11.88 10.48 11.96V12.02C11.11 12.11 11.5 12.5 11.5 13.08C11.5 13.78 10.92 14.28 10.12 14.28C9.37 14.28 8.85 13.86 8.76 13.18H9.62C9.68 13.47 9.88 13.63 10.18 13.63C10.5 13.63 10.7 13.42 10.7 13.07C10.7 12.71 10.48 12.5 10.04 12.5H9.68V11.86H10.02C10.39 11.86 10.6 11.67 10.6 11.34C10.6 11.02 10.4 10.83 10.11 10.83C9.84 10.83 9.66 10.99 9.6 11.24H9.05V11.15ZM13.72 14.2V11.14L12.74 11.74V10.96L13.84 10.22H14.55V14.2H13.72Z"
            fill="#1A73E8"
          />
        </svg>
      );

    case "google_drive":
    case "drive":
      return (
        <svg {...common}>
          <path d="M8.55 3.6H15.45L21.4 14H14.5L8.55 3.6Z" fill="#FFBA00" />
          <path d="M8.55 3.6L2.6 14L6.05 20L12 9.6L8.55 3.6Z" fill="#00AC47" />
          <path d="M6.05 20H17.95L21.4 14H9.5L6.05 20Z" fill="#2684FC" />
          <path d="M14.5 14H21.4L17.95 20H14.5V14Z" fill="#EA4335" opacity="0.88" />
          <path d="M8.55 3.6L12 9.6L15.45 3.6H8.55Z" fill="#0066DA" opacity="0.82" />
        </svg>
      );

    case "microsoft_365":
    case "microsoft":
    case "outlook":
      return (
        <svg {...common}>
          <rect x="3" y="3" width="8.3" height="8.3" rx="1.2" fill="#F25022" />
          <rect x="12.7" y="3" width="8.3" height="8.3" rx="1.2" fill="#7FBA00" />
          <rect x="3" y="12.7" width="8.3" height="8.3" rx="1.2" fill="#00A4EF" />
          <rect x="12.7" y="12.7" width="8.3" height="8.3" rx="1.2" fill="#FFB900" />
        </svg>
      );

    case "github":
      return (
        <svg {...common}>
          <path
            fillRule="evenodd"
            clipRule="evenodd"
            d="M12 2.2C6.58 2.2 2.2 6.58 2.2 12C2.2 16.34 5.01 20.01 8.91 21.31C9.4 21.4 9.58 21.1 9.58 20.84C9.58 20.61 9.57 19.84 9.57 19.01C6.84 19.6 6.26 17.85 6.26 17.85C5.82 16.72 5.18 16.42 5.18 16.42C4.29 15.81 5.25 15.83 5.25 15.83C6.23 15.9 6.75 16.84 6.75 16.84C7.62 18.33 9.04 17.9 9.6 17.65C9.69 17.02 9.94 16.59 10.22 16.34C8.04 16.09 5.75 15.25 5.75 11.49C5.75 10.42 6.13 9.54 6.76 8.86C6.66 8.61 6.32 7.6 6.86 6.24C6.86 6.24 7.69 5.97 9.56 7.24C10.35 7.02 11.18 6.91 12.01 6.91C12.84 6.91 13.67 7.02 14.46 7.24C16.33 5.97 17.16 6.24 17.16 6.24C17.7 7.6 17.36 8.61 17.26 8.86C17.89 9.54 18.27 10.42 18.27 11.49C18.27 15.26 15.97 16.09 13.79 16.33C14.14 16.63 14.45 17.23 14.45 18.14C14.45 19.45 14.44 20.51 14.44 20.84C14.44 21.1 14.62 21.41 15.12 21.31C19.01 20.01 21.8 16.34 21.8 12C21.8 6.58 17.42 2.2 12 2.2Z"
            fill="currentColor"
          />
        </svg>
      );

    case "linear":
      return (
        <svg {...common}>
          <circle cx="12" cy="12" r="9.5" fill="#5E6AD2" />
          <path
            d="M4.2 13.9L10.1 19.8C7.12 19.06 4.94 16.88 4.2 13.9Z"
            fill="#FFFFFF"
            opacity="0.96"
          />
          <path
            d="M3.9 10.7L13.3 20.1C12.88 20.16 12.44 20.2 12 20.2C11.75 20.2 11.51 20.18 11.27 20.16L3.84 12.73C3.82 12.49 3.8 12.25 3.8 12C3.8 11.56 3.84 11.12 3.9 10.7Z"
            fill="#FFFFFF"
            opacity="0.92"
          />
          <path
            d="M5.15 7.95L16.05 18.85C15.65 19.16 15.22 19.44 14.76 19.68L4.32 9.24C4.56 8.78 4.84 8.35 5.15 7.95Z"
            fill="#FFFFFF"
            opacity="0.86"
          />
          <path
            d="M7.35 5.75L18.25 16.65C17.95 17.07 17.61 17.47 17.24 17.83L6.17 6.76C6.53 6.39 6.93 6.05 7.35 5.75Z"
            fill="#FFFFFF"
            opacity="0.22"
          />
        </svg>
      );

    case "slack":
      return (
        <svg {...common}>
          {/* Top-left blue */}
          <path d="M6.2 14.4A2.1 2.1 0 1 1 4.1 12.3H6.2V14.4Z" fill="#E01E5A" />
          <path d="M7.25 14.4A2.1 2.1 0 1 1 11.45 14.4V19.65A2.1 2.1 0 1 1 7.25 19.65V14.4Z" fill="#E01E5A" />
          {/* Top-left cyan */}
          <path d="M9.6 6.2A2.1 2.1 0 1 1 11.7 4.1V6.2H9.6Z" fill="#36C5F0" />
          <path d="M9.6 7.25A2.1 2.1 0 1 1 9.6 11.45H4.35A2.1 2.1 0 1 1 4.35 7.25H9.6Z" fill="#36C5F0" />
          {/* Top-right green */}
          <path d="M17.8 9.6A2.1 2.1 0 1 1 19.9 11.7H17.8V9.6Z" fill="#2EB67D" />
          <path d="M16.75 9.6A2.1 2.1 0 1 1 12.55 9.6V4.35A2.1 2.1 0 1 1 16.75 4.35V9.6Z" fill="#2EB67D" />
          {/* Bottom-right gold */}
          <path d="M14.4 17.8A2.1 2.1 0 1 1 12.3 19.9V17.8H14.4Z" fill="#ECB22E" />
          <path d="M14.4 16.75A2.1 2.1 0 1 1 14.4 12.55H19.65A2.1 2.1 0 1 1 19.65 16.75H14.4Z" fill="#ECB22E" />
        </svg>
      );

    case "notion":
      return (
        <svg {...common}>
          <path
            d="M4.6 4.9L16.3 3.9L19.6 6.2V18.8L7.6 19.9L4.6 16.8V4.9Z"
            fill="#FFFFFF"
            stroke="#1F2428"
            strokeWidth="1.25"
            strokeLinejoin="round"
          />
          <path d="M4.6 4.9L7.6 7.2L19.6 6.2" stroke="#1F2428" strokeWidth="1.15" strokeLinejoin="round" />
          <path
            d="M9.6 17V9.9L11.2 9.8L15.1 15.1V9.5L16.7 9.4V16.6L15.1 16.7L11.2 11.4V16.9L9.6 17Z"
            fill="#14171A"
          />
        </svg>
      );

    case "apple_notes":
      return (
        <svg {...common}>
          <rect x="3" y="3" width="18" height="18" rx="4.2" fill="#FBFBF9" />
          <path d="M3 7.2C3 4.88 4.88 3 7.2 3H16.8C19.12 3 21 4.88 21 7.2V8.4H3V7.2Z" fill="#FFCC00" />
          <line x1="3" y1="8.6" x2="21" y2="8.6" stroke="#E2B000" strokeWidth="0.9" />
          <line x1="6.2" y1="12.2" x2="17.8" y2="12.2" stroke="#CBD2D9" strokeWidth="1.15" strokeLinecap="round" />
          <line x1="6.2" y1="15.3" x2="17.8" y2="15.3" stroke="#CBD2D9" strokeWidth="1.15" strokeLinecap="round" />
          <line x1="6.2" y1="18.2" x2="14.2" y2="18.2" stroke="#CBD2D9" strokeWidth="1.15" strokeLinecap="round" />
        </svg>
      );

    case "imessage":
      return (
        <svg {...common}>
          <rect x="2.5" y="2.5" width="19" height="19" rx="4.8" fill="#34C759" />
          <path
            d="M12 6.5C8.13 6.5 5 9.02 5 12.12C5 13.75 5.87 15.22 7.27 16.24C7.13 17.07 6.66 17.84 6.1 18.35C7.34 18.28 8.58 17.86 9.52 17.28C10.31 17.57 11.14 17.74 12 17.74C15.87 17.74 19 15.22 19 12.12C19 9.02 15.87 6.5 12 6.5Z"
            fill="#FFFFFF"
          />
        </svg>
      );

    case "apple_reminders":
      return (
        <svg {...common}>
          <rect x="3" y="3" width="18" height="18" rx="4.2" fill="#FFFFFF" />
          <circle cx="7.3" cy="8.1" r="1.45" fill="#007AFF" />
          <line x1="10.5" y1="8.1" x2="17.6" y2="8.1" stroke="#CBD2D9" strokeWidth="1.5" strokeLinecap="round" />
          <circle cx="7.3" cy="12" r="1.45" fill="#FF3B30" />
          <line x1="10.5" y1="12" x2="17.6" y2="12" stroke="#CBD2D9" strokeWidth="1.5" strokeLinecap="round" />
          <circle cx="7.3" cy="15.9" r="1.45" fill="#FF9500" />
          <line x1="10.5" y1="15.9" x2="17.6" y2="15.9" stroke="#CBD2D9" strokeWidth="1.5" strokeLinecap="round" />
        </svg>
      );

    case "things3":
      return (
        <svg {...common}>
          <rect x="3" y="3" width="18" height="18" rx="4.6" fill="#2D7BF0" />
          <rect x="5.4" y="5.4" width="13.2" height="13.2" rx="3" stroke="#FFFFFF" strokeWidth="1.4" opacity="0.35" />
          <path
            d="M8.1 12.3L10.8 15L16.3 9.1"
            stroke="#FFFFFF"
            strokeWidth="2.35"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      );

    case "obsidian":
      return (
        <svg {...common}>
          <polygon points="14.8,2.6 20.1,9.3 16.5,20.8 11.4,21.4 4.8,14.6 7.9,5.5" fill="#6C31E3" />
          <polygon points="14.8,2.6 20.1,9.3 13.7,12.2 11.6,5.8" fill="#A882FF" />
          <polygon points="13.7,12.2 20.1,9.3 16.5,20.8 12.2,17.2" fill="#8B5CF6" />
          <polygon points="7.9,5.5 11.6,5.8 13.7,12.2 4.8,14.6" fill="#7C3AED" />
          <polygon points="4.8,14.6 13.7,12.2 12.2,17.2 11.4,21.4" fill="#4C1D95" />
        </svg>
      );

    case "whatsapp":
      return (
        <svg {...common}>
          <path
            d="M12.02 2.4C6.78 2.4 2.52 6.64 2.52 11.86C2.52 13.69 3.04 15.4 3.96 16.85L2.6 21.6L7.51 20.32C8.88 21.07 10.41 21.49 12.02 21.49C17.26 21.49 21.52 17.25 21.52 12.03C21.52 6.64 17.26 2.4 12.02 2.4Z"
            fill="#25D366"
          />
          <path
            d="M9.55 8.15C9.35 7.72 9.15 7.71 8.96 7.7H8.46C8.28 7.7 7.99 7.77 7.75 8.03C7.51 8.29 6.83 8.93 6.83 10.22C6.83 11.51 7.77 12.76 7.9 12.94C8.03 13.12 9.72 15.86 12.39 16.92C14.61 17.8 15.06 17.62 15.54 17.57C16.02 17.52 17.09 16.94 17.31 16.33C17.53 15.72 17.53 15.2 17.46 15.09C17.39 14.98 17.21 14.91 16.95 14.78C16.69 14.65 15.4 14.01 15.16 13.92C14.92 13.83 14.75 13.79 14.57 14.05C14.39 14.31 13.9 14.91 13.75 15.09C13.6 15.27 13.45 15.29 13.19 15.16C12.93 15.03 12.09 14.75 11.09 13.86C10.31 13.17 9.79 12.32 9.64 12.06C9.49 11.8 9.62 11.66 9.75 11.53C9.87 11.41 10.01 11.22 10.14 11.07C10.27 10.92 10.32 10.81 10.41 10.63C10.5 10.45 10.45 10.3 10.39 10.17C10.32 10.04 9.81 8.73 9.55 8.15Z"
            fill="#FFFFFF"
          />
        </svg>
      );

    case "apple_podcasts":
      return (
        <svg {...common}>
          <rect x="2.6" y="2.6" width="18.8" height="18.8" rx="4.6" fill="#9B3CE0" />
          <circle cx="12" cy="10.2" r="1.75" fill="#FFFFFF" />
          <path
            d="M9.6 13.9C9.6 12.8 10.65 12.4 12 12.4C13.35 12.4 14.4 12.8 14.4 13.9L13.75 18.2C13.66 18.75 13.2 19.1 12.64 19.1H11.36C10.8 19.1 10.34 18.75 10.25 18.2L9.6 13.9Z"
            fill="#FFFFFF"
          />
          <path
            d="M8.6 13.4C7.7 12.55 7.2 11.42 7.2 10.15C7.2 7.52 9.35 5.4 12 5.4C14.65 5.4 16.8 7.52 16.8 10.15C16.8 11.42 16.3 12.55 15.4 13.4"
            stroke="#FFFFFF"
            strokeWidth="1.45"
            strokeLinecap="round"
            opacity="0.82"
          />
          <path
            d="M6.8 15.2C5.5 13.9 4.8 12.1 4.8 10.15C4.8 6.2 8.02 3.1 12 3.1"
            stroke="#FFFFFF"
            strokeWidth="1.2"
            strokeLinecap="round"
            opacity="0.45"
          />
        </svg>
      );

    case "local_folders":
      return (
        <svg {...common}>
          <path
            d="M2.8 7.2C2.8 5.98 3.78 5 5 5H9.4L11.2 7H19C20.22 7 21.2 7.98 21.2 9.2V17.4C21.2 18.62 20.22 19.6 19 19.6H5C3.78 19.6 2.8 18.62 2.8 17.4V7.2Z"
            fill="#2B8EF3"
          />
          <path
            d="M2.8 9.2C2.8 8.32 3.52 7.6 4.4 7.6H19.6C20.48 7.6 21.2 8.32 21.2 9.2V17.4C21.2 18.62 20.22 19.6 19 19.6H5C3.78 19.6 2.8 18.62 2.8 17.4V9.2Z"
            fill="#56B4FF"
          />
        </svg>
      );

    case "claude-desktop":
    case "claude-code":
      return (
        <svg {...common}>
          <g stroke="#D97757" strokeWidth="2.1" strokeLinecap="round">
            <line x1="12" y1="3.4" x2="12" y2="20.6" />
            <line x1="3.4" y1="12" x2="20.6" y2="12" />
            <line x1="5.9" y1="5.9" x2="18.1" y2="18.1" />
            <line x1="18.1" y1="5.9" x2="5.9" y2="18.1" />
          </g>
          <circle cx="12" cy="12" r="2.6" fill="#D97757" />
        </svg>
      );

    case "cursor":
      return (
        <svg {...common}>
          <polygon points="12,2.8 20.2,7.5 12,12.2 3.8,7.5" fill="#E4E4E7" />
          <polygon points="3.8,7.5 12,12.2 12,21.2 3.8,16.5" fill="#71717A" />
          <polygon points="20.2,7.5 20.2,16.5 12,21.2 12,12.2" fill="#A1A1AA" />
          <polygon points="12,5.6 16.8,12 12,18.2 9.4,12" fill="#18181B" opacity="0.72" />
        </svg>
      );

    case "windsurf":
      return (
        <svg {...common}>
          <path
            d="M4.2 17.5C6.4 10.6 10.2 6.3 15.8 5.2C14.1 8.8 13.7 12.1 14.3 15.4C11.4 14.8 8.3 15.4 4.2 17.5Z"
            fill="#09B6A2"
          />
          <path
            d="M11.6 18.8C13.7 13.4 16.5 10.1 20.2 8.7C19.1 12.1 19.1 15.1 19.8 18.1C17.2 17.4 14.6 17.6 11.6 18.8Z"
            fill="#38BDF8"
            opacity="0.9"
          />
        </svg>
      );

    case "enterprise_brain":
      return (
        <svg {...common}>
          <rect x="4" y="10" width="3.2" height="9" rx="1.6" fill="#FF9A62" />
          <rect x="10.4" y="5" width="3.2" height="14" rx="1.6" fill="#C7DF4E" />
          <rect x="16.8" y="8" width="3.2" height="11" rx="1.6" fill="#7BB5C2" />
        </svg>
      );

    case "universal-http":
    case "mercury":
    default:
      return (
        <svg {...common}>
          <rect x="4" y="9.5" width="3" height="9.5" rx="1.5" fill="#7BB5C2" />
          <rect x="10.5" y="4.5" width="3" height="14.5" rx="1.5" fill="#C7DF4E" />
          <rect x="17" y="7.5" width="3" height="11.5" rx="1.5" fill="#E9EEEA" />
        </svg>
      );
  }
}

interface AppBrandTileProps {
  id: BrandAppId;
  size?: number;
  connected?: boolean;
  style?: CSSProperties;
}

/** Premium obsidian-glass squircle tile holding the authentic multi-color app logo. */
export function AppBrandTile({ id, size = 40, connected = false, style }: AppBrandTileProps) {
  const meta = brandMeta(id);
  const iconSize = Math.round(size * 0.56);
  return (
    <span
      className={`brand-tile${connected ? " connected" : ""}`}
      style={{
        width: size,
        height: size,
        background: `radial-gradient(circle at 28% 22%, ${meta.bg}, rgba(14, 23, 28, 0.85))`,
        borderColor: connected ? `${meta.accent}66` : "var(--border-strong)",
        boxShadow: connected ? `0 0 0 1px ${meta.accent}22, 0 8px 20px -10px ${meta.accent}` : undefined,
        ...style,
      }}
      data-brand-logo={id}
    >
      <AppBrandIcon id={id} size={iconSize} />
      {connected ? (
        <span
          className="brand-tile-dot"
          style={{ background: "#C7DF4E" }}
          role="img"
          aria-label="Connected"
        />
      ) : null}
    </span>
  );
}
