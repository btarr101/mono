import { Button, CopyButton as MantineCopyButton } from '@mantine/core'

interface CopyButtonProps {
  value: string
  label?: string
}

export const CopyButton = ({ value, label = 'Copy' }: CopyButtonProps) => (
  <MantineCopyButton timeout={1500} value={value}>
    {({ copied, copy }) => (
      <Button color="accent" size="compact-xs" variant="subtle" onClick={copy}>
        {copied ? 'Copied' : label}
      </Button>
    )}
  </MantineCopyButton>
)
