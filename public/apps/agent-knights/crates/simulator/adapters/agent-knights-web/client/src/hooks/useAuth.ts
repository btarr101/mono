import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { fetchAuthMe, loginAdmin, logoutAdmin } from '../api/auth'
import { apiErrorMessage } from '../api/client'
import type { AuthMe } from '../api/types'

export const authMeQueryKey = ['auth', 'me'] as const

export const useAuthMe = () =>
  useQuery({
    queryKey: authMeQueryKey,
    queryFn: fetchAuthMe,
    staleTime: 15_000,
    retry: false,
  })

export type AuthStatus =
  | { state: 'loading' }
  | { state: 'error'; message: string; retry: () => void }
  | { state: 'anonymous' }
  | { state: 'admin'; username: string | null }

export const useAuthStatus = (): AuthStatus => {
  const query = useAuthMe()
  if (query.isPending) return { state: 'loading' }
  if (query.isError && !query.data) {
    return {
      state: 'error',
      message: apiErrorMessage(query.error),
      retry: () => void query.refetch(),
    }
  }
  if (query.data?.admin) return { state: 'admin', username: query.data.username }
  return { state: 'anonymous' }
}

export const useLoginMutation = () => {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ username, password }: { username: string; password: string }) =>
      loginAdmin(username, password),
    onSuccess: (data: AuthMe) => {
      queryClient.setQueryData(authMeQueryKey, data)
    },
  })
}

export const useLogoutMutation = () => {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: logoutAdmin,
    onSuccess: () => {
      queryClient.setQueryData<AuthMe>(authMeQueryKey, { admin: false, username: null })
      // Token-bearing admin queries must not linger in memory after sign-out.
      queryClient.removeQueries({ queryKey: ['handoff'] })
      queryClient.removeQueries({ queryKey: ['creation'] })
      queryClient.removeQueries({ queryKey: ['resume'] })
    },
  })
}
