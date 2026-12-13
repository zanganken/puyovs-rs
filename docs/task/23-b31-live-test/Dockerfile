FROM debian:bookworm

WORKDIR /mnt/pvssrv

RUN apt-get update && \
    apt-get install -y wget gnupg2 winbind cabextract

COPY wine.gpg /usr/share/keyrings/
COPY debian.sources /etc/apt/sources.list.d/debian.sources

RUN dpkg --add-architecture i386 && \
    apt-get update && \
    apt-get install -y winehq-stable

RUN wget https://raw.githubusercontent.com/Winetricks/winetricks/master/src/winetricks && \
    chmod +x winetricks && \
    ./winetricks msxml6

## Cleanup unnecessary files
RUN apt-get clean && \
    rm -rf /var/lib/apt/lists/* /tmp/* /var/tmp/*

ENV WINEDEBUG=fixme-all

COPY PuyoVSServer.exe /mnt/pvssrv/
COPY launch.sh /root/
#ENTRYPOINT ["/usr/bin/wine","/mnt/pvssrv/PuyoVSServer.exe"]
RUN chmod gou+x /root/launch.sh
CMD ["/root/launch.sh"]
