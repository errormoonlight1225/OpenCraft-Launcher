FROM node:20-alpine
WORKDIR /app
COPY package.json ./
RUN npm install --omit=dev
COPY index.js ./
ENV PORT=7650
EXPOSE 7650
EXPOSE 7650/udp
USER node
CMD ["node", "index.js"]
