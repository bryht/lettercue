//! 网络读写的空闲超时：连接中途断掉（例如电脑睡眠后醒来、换了网络）时，
//! 服务器不会再回应，系统也可能很久都不报告连接已断。没有超时，同步会一直等下去，界面停在“正在同步”。

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::Sleep;

/// 包住一条连接：读或写持续 `limit` 没有任何进展时返回 [`io::ErrorKind::TimedOut`]。
pub(crate) struct IdleTimeout<S> {
    inner: S,
    limit: Duration,
    read: Option<Pin<Box<Sleep>>>,
    write: Option<Pin<Box<Sleep>>>,
}

impl<S> IdleTimeout<S> {
    pub(crate) fn new(inner: S, limit: Duration) -> Self {
        Self {
            inner,
            limit,
            read: None,
            write: None,
        }
    }
}

impl<S> std::fmt::Debug for IdleTimeout<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IdleTimeout")
            .field("limit", &self.limit)
            .finish_non_exhaustive()
    }
}

fn timed_out() -> io::Error {
    io::Error::new(
        io::ErrorKind::TimedOut,
        mail_core::i18n::tr(
            "服务器长时间没有回应，连接可能已断开",
            "The server stopped responding; the connection may have dropped",
        ),
    )
}

/// 操作还在等待时开始（或继续）计时，到时返回超时错误；有进展时停止计时。
fn watch<T>(
    deadline: &mut Option<Pin<Box<Sleep>>>,
    limit: Duration,
    cx: &mut Context<'_>,
    result: Poll<io::Result<T>>,
) -> Poll<io::Result<T>> {
    if result.is_ready() {
        *deadline = None;
        return result;
    }
    let sleep = deadline.get_or_insert_with(|| Box::pin(tokio::time::sleep(limit)));
    match sleep.as_mut().poll(cx) {
        Poll::Ready(()) => {
            *deadline = None;
            Poll::Ready(Err(timed_out()))
        }
        Poll::Pending => Poll::Pending,
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for IdleTimeout<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = &mut *self;
        let result = Pin::new(&mut this.inner).poll_read(cx, buf);
        watch(&mut this.read, this.limit, cx, result)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for IdleTimeout<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = &mut *self;
        let result = Pin::new(&mut this.inner).poll_write(cx, buf);
        if result.is_ready() {
            // 发出新命令：之前没读完就被放弃的等待不再计入。
            this.read = None;
        }
        watch(&mut this.write, this.limit, cx, result)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = &mut *self;
        let result = Pin::new(&mut this.inner).poll_flush(cx);
        watch(&mut this.write, this.limit, cx, result)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = &mut *self;
        let result = Pin::new(&mut this.inner).poll_shutdown(cx);
        watch(&mut this.write, this.limit, cx, result)
    }
}

/// 限时完成连接（DNS、TCP、TLS 握手）。
pub(crate) async fn within<T, E>(
    limit: Duration,
    work: impl std::future::Future<Output = Result<T, E>>,
) -> Result<T, crate::SyncError>
where
    crate::SyncError: From<E>,
{
    match tokio::time::timeout(limit, work).await {
        Ok(result) => Ok(result?),
        Err(_) => Err(crate::SyncError::Network(
            mail_core::i18n::tr(
                "连接服务器超时，请检查网络",
                "Timed out connecting to the server. Check your network",
            )
            .into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test(start_paused = true)]
    async fn silent_peer_times_out() {
        let (client, mut server) = tokio::io::duplex(64);
        let mut client = IdleTimeout::new(client, Duration::from_secs(5));
        server.write_all(b"hi").await.unwrap();
        let mut buf = [0u8; 2];
        client.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, b"hi");
        let err = client.read_u8().await.unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    }

    #[tokio::test(start_paused = true)]
    async fn slow_but_steady_peer_is_fine() {
        let (client, mut server) = tokio::io::duplex(64);
        let mut client = IdleTimeout::new(client, Duration::from_secs(5));
        let writer = tokio::spawn(async move {
            for _ in 0..5 {
                tokio::time::sleep(Duration::from_secs(4)).await;
                server.write_all(b"x").await.unwrap();
            }
        });
        let mut buf = [0u8; 5];
        client.read_exact(&mut buf).await.unwrap();
        writer.await.unwrap();
    }
}
