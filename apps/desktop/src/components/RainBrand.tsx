// Official Mercury Brain (by Rain) brand mark & lockup:
// Three vertical Rain strokes of graduated heights + rising Éclaircie (#FF9A62) dot
// paired with the Mercury Brain sovereign local wordmark.

interface RainMarkProps {
  size?: number;
  variant?: "light" | "dark" | "pousse";
}

export function RainMark({ size = 26, variant = "dark" }: RainMarkProps) {
  const strokeColor = variant === "dark" ? "#E9EEEA" : variant === "pousse" ? "#C7DF4E" : "#16232A";
  const accentStroke = variant === "light" ? "#5B6B70" : "#C7DF4E";
  return (
    <svg width={size} height={size} viewBox="0 0 28 28" fill="none" aria-hidden="true">
      <rect x="4" y="6" width="3.2" height="12.5" rx="1.6" fill={strokeColor} />
      <rect x="10.4" y="3.5" width="3.2" height="17.5" rx="1.6" fill={accentStroke} />
      <rect x="16.8" y="8" width="3.2" height="11.5" rx="1.6" fill={strokeColor} />
      <circle cx="23.4" cy="19.5" r="2.7" fill="#FF9A62" />
    </svg>
  );
}

export function RainLockup({
  title = "Mercury Brain",
  subtitle = "by rain",
}: {
  title?: string;
  subtitle?: string;
}) {
  return (
    <span className="rain-lockup">
      <RainMark size={26} variant="dark" />
      <span className="rain-lockup-text">
        <span className="rain-wordmark">{title}</span>
        <span className="rain-submark">{subtitle}</span>
      </span>
    </span>
  );
}
