import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { fetchAuthMe, loginAdmin, logoutAdmin } from '../api/auth'
import type { AuthMe } from '../api/types'

export const authMeQueryKey = ['auth', 'me'] as const

export const useAuthMe = () =>
  useQuery({
    queryKey: authMeQueryKey,
    queryFn: fetchAuthMe,
    staleTime: 15_000,
    retry: false,
  })

export const useLoginMutation = () => {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ username, password }: { username: string; password: string }) =>
      loginAdmin(username, password),
    onSuccess: (data: AuthMe) => {
      queryClient.setQueryData(authMeQueryKey, data)
      void queryClient.invalidateQueries()
    },
  })
}

export const useLogoutMutation = () => {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: logoutAdmin,
    onSuccess: () => {
      queryClient.setQueryData<AuthMe>(authMeQueryKey, { admin: false, username: null })
      void queryClient.invalidateQueries()
    },
  })
}
