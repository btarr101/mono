import { Fragment, useState } from 'react'

const SCRYFALL_SYMBOL_BASE = 'https://svgs.scryfall.io/card-symbols/'

const symbolCode = (symbol: string) =>
  symbol
    .trim()
    .toUpperCase()
    .replace(/[^A-Z0-9]/g, '')

interface ManaSymbolProps {
  symbol: string
  className?: string
}

export const ManaSymbol = ({ symbol, className }: ManaSymbolProps) => {
  const [failed, setFailed] = useState(false)
  const code = symbolCode(symbol)
  const classes = ['mana-symbol', className].filter(Boolean).join(' ')

  if (!code || failed) {
    return <span className={`${classes} mana-fallback`}>{symbol}</span>
  }

  return (
    <img
      alt={`{${symbol}}`}
      className={classes}
      draggable={false}
      src={`${SCRYFALL_SYMBOL_BASE}${code}.svg`}
      title={`{${symbol}}`}
      onError={() => setFailed(true)}
    />
  )
}

interface ManaTextProps {
  text: string
  className?: string
}

export const ManaText = ({ text, className }: ManaTextProps) => (
  <span className={className}>
    {text.split(/(\{[^}]+\})/g).map((part, index) => {
      const match = /^\{([^}]+)\}$/.exec(part)
      if (match?.[1]) {
        return <ManaSymbol key={`${part}-${index}`} symbol={match[1]} />
      }
      return <Fragment key={`text-${index}`}>{part}</Fragment>
    })}
  </span>
)
