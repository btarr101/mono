import { useQuery } from '@tanstack/react-query'

import { cardLookupName, fetchCardDetails } from '../api/cards'

export const cardQueryKey = (name: string) => ['card', cardLookupName(name).toLowerCase()] as const

export const useCardDetails = (name: string | null | undefined) =>
  useQuery({
    queryKey: cardQueryKey(name ?? ''),
    queryFn: () => fetchCardDetails(name ?? ''),
    enabled: Boolean(name),
    staleTime: Number.POSITIVE_INFINITY,
    gcTime: 30 * 60 * 1000,
    retry: false,
  })
