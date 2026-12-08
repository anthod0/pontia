use strict;
use warnings;
use Fcntl qw(:flock);
use File::Path qw(make_path);
use File::Temp qw(tempdir);

my $bin = shift // "$ENV{HOME}/.local/bin";
make_path($bin);
open my $lock, ">>", "$bin/.pontia-update.lock" or die "open update lock: $!";
flock($lock, LOCK_EX | LOCK_NB) or die "Another Pontia update is running; retry installation.";
my $stage = tempdir(".pontia-install.XXXXXXXX", DIR => $bin, CLEANUP => 1);
system("/usr/bin/tar", "-xf", "-", "-C", $stage) == 0 or die "Cannot extract Pontia binaries";
my $daemon = "$bin/pontiad";
my $previous = -e $daemon || -l $daemon;
if ($previous) {
    link($daemon, "$stage/previous") or die "Cannot back up $daemon: $!";
}
rename("$stage/pontiad", $daemon) or die "Cannot install pontiad: $!";
unless (rename("$stage/pontia", "$bin/pontia")) {
    my $error = $!;
    if ($previous) {
        rename("$stage/previous", $daemon) or die "Cannot restore pontiad: $!";
    } else {
        unlink($daemon) or die "Cannot roll back pontiad: $!";
    }
    die "Cannot install pontia: $error";
}
