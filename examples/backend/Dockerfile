FROM debian:trixie-slim
WORKDIR /app
COPY --chmod=0555 api /app/api
ENV KUMIR_BIND=0.0.0.0:8080
EXPOSE 8080
USER 65534:65534
ENTRYPOINT ["/app/api"]
