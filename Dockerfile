# Stage 1: Build
FROM rust:alpine AS builder

# Install build dependencies
# duckdb bundled may require cmake and other tools
RUN apk add --no-cache musl-dev build-base pkgconfig openssl-dev cmake git

WORKDIR /usr/src/expense_settle
COPY . .

# Build the application in release mode
RUN cargo build --release

# Stage 2: Runtime
FROM alpine:latest

# Install runtime dependencies
# openssl-libs might be needed if openssl is used
RUN apk add --no-cache libgcc libstdc++ openssl

WORKDIR /app

# Copy the binary from the builder stage
COPY --from=builder /usr/src/expense_settle/target/release/expense_settle /app/expense_settle

# Copy the public directory for static assets
COPY --from=builder /usr/src/expense_settle/public /app/public

# Set environment variables
ENV APP_HOST=0.0.0.0
ENV APP_PORT=8080

# Expose the port
EXPOSE 8080

# Start the application
CMD ["./expense_settle"]
