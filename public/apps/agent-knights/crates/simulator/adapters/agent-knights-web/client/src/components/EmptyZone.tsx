interface EmptyZoneProps {
  text: string
}

export const EmptyZone = ({ text }: EmptyZoneProps) => (
  <div className="zone-empty">
    <span aria-hidden="true" className="zone-empty-mark" />
    <p>{text}</p>
  </div>
)
