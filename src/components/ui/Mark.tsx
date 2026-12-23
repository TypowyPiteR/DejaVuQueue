// Znak aplikacji — ta sama geometria co ikona (wariant B3a z 2026-12-23): pierścień na 61% kwadratu
// o grubej ściance, ogonek gruby jak ścianka, sięgający środka pierścienia; w kolorze tekstu.

export function Mark({ className, strike = false }: { className?: string; strike?: boolean }) {
  return (
    <svg
      className={className}
      viewBox="0 0 1024 1024"
      aria-hidden="true"
      fill="none"
      stroke="currentColor"
      strokeWidth="150"
      strokeLinecap="round"
    >
      <circle cx="494.5" cy="494.5" r="235" />
      <path d="M561.7 561.7L738.4 738.4" />
      {/* Przekreślenie — znak stanu „nieczynny” na ekranie stanu; cieńsze od ścianki, żeby nie zlewało
          się z nią i przecinało otwór czytelnie. */}
      {strike && <path d="M300 704L724 280" strokeWidth="110" />}
    </svg>
  );
}
