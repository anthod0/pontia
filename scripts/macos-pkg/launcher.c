#include <stdio.h>
#include <unistd.h>

int main(void) {
    execl("/Library/Pontia/activate", "activate", "--dashboard", (char *)NULL);
    perror("/Library/Pontia/activate");
    return 1;
}
