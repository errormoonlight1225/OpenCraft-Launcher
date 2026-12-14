FROM node:20-alpine
WORKDIR /app
COPY package.json ./
RUN npm install --omit=dev
COPY *.js ./
RUN mkdir -p /app/data && chown node /app/data
VOLUME /app/data
ENV PORT=7650
EXPOSE 7650
EXPOSE 7650/udp
USER node
CMD ["node", "index.js"]
