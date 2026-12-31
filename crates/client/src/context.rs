use std::rc::Rc;

tokio::task_local! {
    static REQUEST_ID: Rc<str>;
}

/// Runs `future` with an id that goes to the logs and to the `x-request-id` header.
pub async fn with_request_id<F: Future>(id: Rc<str>, future: F) -> F::Output {
    REQUEST_ID.scope(id, future).await
}

pub fn request_id() -> Option<Rc<str>> {
    REQUEST_ID.try_with(Rc::clone).ok()
}
