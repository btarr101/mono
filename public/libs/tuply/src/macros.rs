/// Applies a tuple-implementing macro over supported arities.
///
/// Tuples up to 40 elements are supported. Traits generated with this macro
/// that cannot express arbitrarily long tuples (such as `CanPrepend`) become
/// no-ops at the maximum arity.
#[macro_export]
macro_rules! impl_tuple_trait {
    ($macro:ident) => {
        $macro!(
            A;0, B;1, C;2, D;3, E;4, F;5, G;6, H;7, I;8, J;9, K;10, L;11, M;12, N;13, O;14, P;15,
            Q;16, R;17, S;18, T;19, U;20, V;21, W;22, X;23, Y;24, Z;25,
            T26;26, T27;27, T28;28, T29;29, T30;30, T31;31, T32;32, T33;33,
            T34;34, T35;35, T36;36, T37;37, T38;38, T39;39
        );
    };
}
