# TCP Congestion Control
TCP congestion control balances throughput against network collapse. Slow start grows the congestion window exponentially until ssthresh, then congestion avoidance grows it linearly (AIMD). Fast retransmit triggers on three duplicate ACKs; fast recovery avoids returning to slow start. CUBIC and BBR are modern variants: BBR models bottleneck bandwidth and round-trip propagation time instead of treating packet loss as the congestion signal.

# UDP and QUIC
UDP is connectionless, no retransmission, used for DNS, streaming, gaming. QUIC builds reliability, streams and TLS 1.3 encryption over UDP, avoiding TCP head-of-line blocking.
