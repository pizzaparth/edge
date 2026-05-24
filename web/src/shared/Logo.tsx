/** A die that shows five. */
export function Logo({ size = 30 }: { size?: number }) {
  return (
    <svg viewBox="0 0 32 32" width={size} height={size} aria-hidden="true">
      <g transform="rotate(-9 16 16)">
        <rect x="3.5" y="3.5" width="25" height="25" rx="7" fill="var(--accent)" />
        <g fill="#fff">
          <circle cx="10.4" cy="10.4" r="2.5" />
          <circle cx="21.6" cy="10.4" r="2.5" />
          <circle cx="16" cy="16" r="2.5" />
          <circle cx="10.4" cy="21.6" r="2.5" />
          <circle cx="21.6" cy="21.6" r="2.5" />
        </g>
      </g>
    </svg>
  );
}
