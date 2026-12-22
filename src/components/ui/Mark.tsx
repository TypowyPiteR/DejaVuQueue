// Znak aplikacji — ta sama geometria co ikona: gruby pierścień z ogonkiem, w kolorze tekstu.

export function Mark({ className }: { className?: string }) {
  return (
    <svg
      className={className}
      viewBox="0 0 1024 1024"
      aria-hidden="true"
      fill="none"
      stroke="currentColor"
      strokeWidth="104"
      strokeLinecap="round"
    >
      <circle cx="512" cy="492" r="300" />
      <path d="M668 668L812 812" />
    </svg>
  );
}
