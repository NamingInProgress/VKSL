pub fn vec_to_string<T: ToString>(vec: &[T]) -> String {
    let mut result = vec.iter()
        .take(2)
        .map(|x| x.to_string())
        .collect::<Vec<_>>()
        .join(", ");

    if vec.len() > 2 {
        result.push_str(", ...");
    }

    result
}