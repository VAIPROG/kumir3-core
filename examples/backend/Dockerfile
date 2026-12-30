FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979
WORKDIR /app
COPY --chmod=0555 api /app/api
COPY --chmod=0444 index.html /app/index.html
RUN mkdir /data && chown 65534:65534 /data
ENV KUMIR_BIND=0.0.0.0:8080 KUMIR_WEB=/app/index.html KUMIR_DATA=/data/progress.json
EXPOSE 8080
USER 65534:65534
ENTRYPOINT ["/app/api"]
