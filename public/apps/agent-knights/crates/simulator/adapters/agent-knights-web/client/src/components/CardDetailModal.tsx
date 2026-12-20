import { useState } from 'react'

import type { GameObjectView, PublicPlayerState } from '../api/types'
import { counterSummary } from '../game/game-format'
import { useCardDetails } from '../hooks/useCards'
import { CardArt } from './CardArt'
import { GameSheet } from './GameSheet'
import { ManaSymbol, ManaText } from './ManaSymbols'

interface CardDetailModalProps {
  card: GameObjectView
  count?: number
  players: PublicPlayerState[]
  onClose: () => void
  attachmentCards?: GameObjectView[]
  buffs?: string[]
}

const AttachmentItem = ({ attachment }: { attachment: GameObjectView }) => {
  const query = useCardDetails(attachment.name)
  const src = query.data?.image_uri_small ?? query.data?.image_uri_normal
  const effect = query.data?.oracle_text ?? query.data?.type_line ?? attachment.type_line
  return (
    <div className="ca-item">
      {src ? (
        <img alt={attachment.name} src={src} />
      ) : (
        <span className="zone-thumb" style={{ position: 'relative' }}>
          <CardArt faceDown={attachment.face_down} name={attachment.name} />
        </span>
      )}
      <div>
        <div className="ca-name">{attachment.name}</div>
        {effect && (
          <div className="ca-eff">
            <ManaText text={effect} />
          </div>
        )}
      </div>
    </div>
  )
}

export const CardDetailModal = ({
  card,
  count = 1,
  players,
  onClose,
  attachmentCards = [],
  buffs = [],
}: CardDetailModalProps) => {
  const query = useCardDetails(card.name)
  const [faceChoice, setFaceChoice] = useState<number | null>(null)
  const details = query.data
  const faces = details?.card_faces ?? []
  const defaultFaceIndex = Math.max(
    0,
    faces.findIndex(candidate => candidate.name === card.name),
  )
  const faceIndex = faceChoice ?? defaultFaceIndex
  const face = faces[faceIndex] ?? null

  const name = face?.name ?? details?.name ?? card.name
  const typeLine = face?.type_line ?? details?.type_line ?? card.type_line
  const manaCost = face?.mana_cost ?? details?.mana_cost ?? card.mana_cost
  const oracleText = face?.oracle_text ?? details?.oracle_text ?? null
  const counters = counterSummary(card.counters)

  const ownerName = players.find(player => player.seat === card.owner)?.player_name
  const controllerName = players.find(player => player.seat === card.controller)?.player_name

  const facts: string[] = []
  if (card.power !== null && card.toughness !== null) {
    facts.push(`${card.power}/${card.toughness}`)
  }
  if (details?.power && details.toughness) {
    const base = `${details.power}/${details.toughness}`
    const current = `${card.power ?? details.power}/${card.toughness ?? details.toughness}`
    if (base !== current) facts.push(`Base ${base}`)
  }
  if (count > 1) facts.push(`×${count} stack`)
  if (card.tapped) facts.push('Tapped')
  if (card.face_down) facts.push('Face-down')
  if (card.is_commander) facts.push('Commander')
  if (counters) facts.push(counters)
  if (ownerName && ownerName !== controllerName) facts.push(`Owner ${ownerName}`)
  if (controllerName) facts.push(`Controlled by ${controllerName}`)
  const attachedTo = card.attached_to
  if (attachedTo?.kind === 'player') {
    const attachedPlayer =
      players.find(player => player.seat === attachedTo.seat)?.player_name ??
      `seat ${attachedTo.seat}`
    facts.push(`Attached to ${attachedPlayer}`)
  } else if (attachedTo?.kind === 'object') {
    facts.push(`Attached to object ${attachedTo.object_id}`)
  }

  const scryfallUrl = `https://scryfall.com/search?q=${encodeURIComponent(`!"${card.name}"`)}`

  return (
    <GameSheet opened title="Card" onClose={onClose}>
      <div className="card-sheet">
        <div className="art" style={{ position: 'relative' }}>
          <CardArt name={name} variant="normal" />
        </div>
        <div className="info">
          {faces.length > 1 && (
            <div className="face-switch">
              {faces.map((candidate, index) => (
                <button
                  className={`chipbtn ${faceIndex === index ? 'on' : ''}`}
                  key={candidate.name}
                  type="button"
                  onClick={() => setFaceChoice(index)}
                >
                  {candidate.name}
                </button>
              ))}
            </div>
          )}
          <h3>{name}</h3>
          <div className="type">{typeLine || 'Card'}</div>
          {manaCost && (
            <div aria-label={`Mana cost ${manaCost}`} className="mana-cost">
              <ManaText text={manaCost} />
            </div>
          )}
          <div className="facts">
            {facts.map((fact, index) => (
              <span className="pill" key={`${fact}-${index}`}>
                {fact}
              </span>
            ))}
            {(details?.color_identity ?? []).map(color => (
              <span className="pill color-pill" key={color} title={`Color identity: ${color}`}>
                <ManaSymbol symbol={color} />
              </span>
            ))}
          </div>
          <div className="oracle">
            {query.isPending ? (
              <div className="skeleton" style={{ height: 70, borderRadius: 6 }} />
            ) : oracleText ? (
              <ManaText text={oracleText} />
            ) : query.isError ? (
              'Card details are unavailable from the catalog for this name.'
            ) : (
              'No oracle text.'
            )}
          </div>
          {attachmentCards.length > 0 && (
            <div className="card-attach">
              <div className="ca-title">Attached</div>
              {attachmentCards.map(attachment => (
                <AttachmentItem attachment={attachment} key={attachment.object_id} />
              ))}
            </div>
          )}
          <div className="card-attach">
            <div className="ca-title">Buffs &amp; state</div>
            <div className="ca-buffs">
              {buffs.length === 0 && facts.length === 0 && (
                <span className="pill">No special state</span>
              )}
              {buffs.map((buff, index) => (
                <span className="pill" key={`buff-${buff}-${index}`}>
                  {buff}
                </span>
              ))}
              {facts.map((fact, index) => (
                <span className="pill" key={`state-${fact}-${index}`}>
                  {fact}
                </span>
              ))}
            </div>
          </div>
          <div className="card-actions">
            <a className="btn" href={scryfallUrl} rel="noreferrer" target="_blank">
              View on Scryfall
            </a>
          </div>
        </div>
      </div>
    </GameSheet>
  )
}
