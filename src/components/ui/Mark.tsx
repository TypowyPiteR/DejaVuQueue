// Znak aplikacji — ta sama geometria co ikona: gruby pierścień z ogonkiem, w kolorze tekstu.

export function Mark({ className, strike = false }: { className?: string; strike?: boolean }) {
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
      {/* Przekreślenie — znak stanu „nieczynny” na ekranie stanu */}
      {strike && <path d="M300 704L724 280" />}
    </svg>
  );
}
