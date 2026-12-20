import cardBack from './assets/brand/card-back.svg'
import logoLockup from './assets/brand/logo-lockup.svg'
import logoMark from './assets/brand/logo-mark.svg'
import playerEmber from './assets/brand/player-ember.svg'
import playerHex from './assets/brand/player-hex.svg'
import playerThorn from './assets/brand/player-thorn.svg'
import playerTide from './assets/brand/player-tide.svg'

export const brand = {
  logoMark,
  logoLockup,
  cardBack,
  scryfallCardBack: 'https://backs.scryfall.io/small/0/a/0aeebaf5-8c7d-4636-9e82-8c27447861f7.jpg',
}

export const seatAvatars = [playerEmber, playerTide, playerHex, playerThorn] as const

export const seatNames = ['Ember', 'Tide', 'Hex', 'Thorn'] as const

export const seatColorVar = (seat: number) => `var(--seat-${((seat % 4) + 4) % 4})`

export const seatAvatar = (seat: number) => seatAvatars[((seat % 4) + 4) % 4] ?? playerEmber
