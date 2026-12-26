interface BubbleCloseButtonProps {
  label: string
  onClick: () => void
}

export const BubbleCloseButton = ({ label, onClick }: BubbleCloseButtonProps) => (
  <button
    aria-label={label}
    className="bubble-close"
    title={label}
    type="button"
    onClick={event => {
      event.stopPropagation()
      onClick()
    }}
  >
    <svg
      aria-hidden
      fill="none"
      height="10"
      stroke="currentColor"
      strokeLinecap="round"
      strokeWidth="2"
      viewBox="0 0 12 12"
      width="10"
    >
      <path d="m2.5 2.5 7 7m0-7-7 7" />
    </svg>
  </button>
)
