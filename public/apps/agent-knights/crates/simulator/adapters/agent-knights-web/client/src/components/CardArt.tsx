import { Skeleton } from '@mantine/core'
import { useState } from 'react'

import { matchCardFace } from '../api/cards'
import { brand } from '../brand'
import { useCardDetails } from '../hooks/useCards'

interface CardArtProps {
  name: string
  faceName?: string
  variant?: 'small' | 'normal'
  faceDown?: boolean
  className?: string
}

export const CardArt = ({
  name,
  faceName,
  variant = 'small',
  faceDown = false,
  className,
}: CardArtProps) => {
  const query = useCardDetails(faceDown ? null : name)
  const [loadedSrc, setLoadedSrc] = useState<string | null>(null)

  if (faceDown) {
    return <img alt="" className={className} src={brand.cardBack} />
  }

  if (query.isPending) {
    return <Skeleton className={className} h="100%" inset={0} pos="absolute" radius={0} w="100%" />
  }

  const face = matchCardFace(query.data?.card_faces ?? [], faceName ?? name)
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
      {!loaded && <Skeleton h="100%" inset={0} pos="absolute" radius={0} w="100%" />}
      <img
        alt={name}
        className={[className, loaded ? null : 'card-art-loading'].filter(Boolean).join(' ')}
        loading="lazy"
        src={src}
        onLoad={() => setLoadedSrc(src)}
      />
    </>
  )
}
