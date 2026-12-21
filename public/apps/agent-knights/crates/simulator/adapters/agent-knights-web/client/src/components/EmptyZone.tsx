import { Box, Stack, Text } from '@mantine/core'

interface EmptyZoneProps {
  text: string
}

export const EmptyZone = ({ text }: EmptyZoneProps) => (
  <Stack
    align="center"
    bd="1px dashed var(--mantine-color-dark-5)"
    bdrs="md"
    bg="var(--mantine-color-dark-7)"
    c="dimmed"
    gap="sm"
    p="lg"
  >
    <Box
      aria-hidden="true"
      bd="1px dashed var(--mantine-color-dark-5)"
      bdrs={4}
      bg="var(--mantine-color-dark-6)"
      h={48}
      w={34}
    />
    <Text m={0} size="xs">
      {text}
    </Text>
  </Stack>
)
