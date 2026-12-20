import { useState } from 'react'

import { brand } from '../brand'
import { useCardDetails } from '../hooks/useCards'

interface CardArtProps {
  name: string
  variant?: 'small' | 'normal'
  faceDown?: boolean
  className?: string
}

export const CardArt = ({ name, variant = 'small', faceDown = false, className }: CardArtProps) => {
  const query = useCardDetails(faceDown ? null : name)
  const [loadedSrc, setLoadedSrc] = useState<string | null>(null)

  if (faceDown) {
    return <img alt="" className={className} src={brand.cardBack} />
  }

  if (query.isPending) {
    return (
      <div
        className={`skeleton ${className ?? ''}`.trim()}
        style={{ position: 'absolute', inset: 0 }}
      />
    )
  }

  const normalizedName = name.trim().toLowerCase()
  const face = query.data?.card_faces.find(
    candidate => candidate.name.trim().toLowerCase() === normalizedName,
  )
  const src =
    variant === 'normal'
      ? (face?.image_uri_normal ??
        face?.image_uri_small ??
        query.data?.image_uri_normal ??
        query.data?.image_uri_small ??
        null)
      : (face?.image_uri_small ??
        face?.image_uri_normal ??
        query.data?.image_uri_small ??
        query.data?.image_uri_normal ??
        null)

  if (!src) {
    return <div className="tile-text">{name}</div>
  }

  const loaded = loadedSrc === src
  return (
    <>
      {!loaded && <div className="skeleton" style={{ position: 'absolute', inset: 0 }} />}
      <img
        alt={name}
        className={className}
        loading="lazy"
        src={src}
        style={{ opacity: loaded ? 1 : 0 }}
        onLoad={() => setLoadedSrc(src)}
      />
    </>
  )
}
