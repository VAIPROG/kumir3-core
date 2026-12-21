FROM debian:trixie-slim
WORKDIR /app
COPY --chmod=0555 api /app/api
COPY --chmod=0444 index.html /app/index.html
RUN mkdir /data && chown 65534:65534 /data
ENV KUMIR_BIND=0.0.0.0:8080 KUMIR_WEB=/app/index.html KUMIR_DATA=/data/progress.json
EXPOSE 8080
USER 65534:65534
ENTRYPOINT ["/app/api"]
